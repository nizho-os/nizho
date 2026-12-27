use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use zbus::{message::Header, zvariant::Value, Connection};

pub const ENFORCE: &str = "org.nizho.nizhod.enforce";
pub const PUT_BACK: &str = "org.nizho.nizhod.put-back";
pub const FORGET: &str = "org.nizho.nizhod.forget";
pub const PORTS: &str = "org.nizho.nizhod.ports";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1";
const PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const INTERFACE: &str = "org.freedesktop.PolicyKit1.Authority";
static REQUEST_ID: AtomicU64 = AtomicU64::new(0);

#[derive(serde::Deserialize, serde::Serialize, zbus::zvariant::Type)]
struct AuthorizationResult {
    authorized: bool,
    challenge: bool,
    details: HashMap<String, String>,
}

/// Asks polkit whether the sender may do `action` (org.nizho.nizhod.policy).
pub async fn check(conn: &Connection, header: &Header<'_>, action: &'static str) -> zbus::fdo::Result<()> {
    let sender = header
        .sender()
        .ok_or_else(|| denied("Missing authenticated bus sender"))?;
    let interactive = header
        .primary()
        .flags()
        .contains(zbus::message::Flags::AllowInteractiveAuth);
    check_sender(conn, sender.as_str(), action, interactive, Duration::from_secs(60)).await
}

/// Refuses every caller that is not root. The bus says who sent the message.
pub async fn root_only(conn: &Connection, header: &Header<'_>) -> zbus::fdo::Result<()> {
    let sender = header.sender().ok_or_else(|| denied("Missing authenticated bus sender"))?.to_owned();
    let user = tokio::time::timeout(Duration::from_secs(5), async {
        zbus::fdo::DBusProxy::new(conn).await?.get_connection_unix_user(sender.into()).await
    }).await;
    match user {
        Ok(Ok(0)) => Ok(()),
        _ => Err(denied("Only for the system itself")),
    }
}

fn denied(message: &str) -> zbus::fdo::Error {
    zbus::fdo::Error::AccessDenied(message.into())
}

async fn check_sender(
    conn: &Connection,
    sender: &str,
    action: &'static str,
    interactive: bool,
    timeout: Duration,
) -> zbus::fdo::Result<()> {
    // This identity comes from the message bus header, never method arguments
    // or a caller-supplied PID (which could be reused before authorization).
    let subject = (
        "system-bus-name",
        HashMap::from([("name", Value::from(sender))]),
    );
    let cancellation = format!(
        "nizho-enforce-{}",
        REQUEST_ID.fetch_add(1, Ordering::Relaxed)
    );
    let args = (
        subject,
        action,
        HashMap::<&str, &str>::new(),
        u32::from(interactive),
        &cancellation,
    );
    let call = conn.call_method(
        Some(AUTHORITY),
        PATH,
        Some(INTERFACE),
        "CheckAuthorization",
        &args,
    );
    let response = match tokio::time::timeout(timeout, call).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(error)) => {
            // The caller gets a fixed text. The cause goes to the journal.
            tracing::warn!(%error, "authorization check could not be made; request denied");
            return Err(denied("Authorization service unavailable; no changes made"));
        }
        Err(_) => {
            // The request is denied either way. A failed cancel only means the
            // prompt may stay on screen, so it is logged and nothing else.
            let cancel = tokio::time::timeout(
                Duration::from_secs(1),
                conn.call_method(
                    Some(AUTHORITY),
                    PATH,
                    Some(INTERFACE),
                    "CancelCheckAuthorization",
                    &(&cancellation,),
                ),
            )
            .await;
            match cancel {
                Ok(Ok(_)) => (),
                Ok(Err(error)) => tracing::warn!(%error, "could not cancel the timed-out authorization request; its prompt may stay open"),
                Err(_) => tracing::warn!("cancelling the timed-out authorization request got no reply; its prompt may stay open"),
            }
            return Err(denied(
                "Administrator authentication timed out; no changes made",
            ));
        }
    };
    let (result,): (AuthorizationResult,) = response
        .body()
        .deserialize()
        .map_err(|_| denied("Invalid authorization reply; no changes made"))?;
    if result.authorized {
        Ok(())
    } else {
        Err(denied(
            "Administrator authentication is required; no changes made",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        sync::{Arc, Mutex},
    };
    use zbus::zvariant::OwnedValue;

    struct TestBus(Child);
    impl Drop for TestBus {
        fn drop(&mut self) {
            if let Err(error) = self.0.kill() {
                eprintln!("could not stop the private test bus: {error}");
            }
            if let Err(error) = self.0.wait() {
                eprintln!("could not reap the private test bus: {error}");
            }
        }
    }

    #[derive(Default)]
    struct Replies {
        allow: bool,
        delay: Duration,
        cancelled: usize,
        calls: Vec<(String, String, u32)>,
    }
    struct Authority(Arc<Mutex<Replies>>);

    #[zbus::interface(name = "org.freedesktop.PolicyKit1.Authority")]
    impl Authority {
        async fn check_authorization(
            &self,
            subject: (String, HashMap<String, OwnedValue>),
            action: String,
            _details: HashMap<String, String>,
            flags: u32,
            _cancellation: String,
        ) -> AuthorizationResult {
            assert_eq!(subject.0, "system-bus-name");
            let sender = <&str>::try_from(subject.1.get("name").unwrap())
                .unwrap()
                .to_owned();
            let (allow, delay) = {
                let mut state = self.0.lock().unwrap();
                state.calls.push((sender, action, flags));
                (state.allow, state.delay)
            };
            tokio::time::sleep(delay).await;
            AuthorizationResult {
                authorized: allow,
                challenge: !allow,
                details: HashMap::new(),
            }
        }

        fn cancel_check_authorization(&self, _id: String) {
            self.0.lock().unwrap().cancelled += 1;
        }
    }

    struct FakeEnforcer(Arc<AtomicU64>);
    struct FakeFirewall(Arc<AtomicU64>);
    #[async_trait::async_trait]
    impl crate::enforcers::AsyncEnforcer for FakeFirewall {
        fn name(&self) -> &'static str { "firewall" }
        async fn enforce(&self) -> Result<(), crate::error::NizhodError> { Ok(()) }
        async fn update_state(&self, state: &crate::state::SharedState) {
            let entry = |scope: &str, more: &[(&'static str, String)]| crate::record::Entry { id: "firewall", scope: scope.into(), label: String::new(), default: "closed".into(),
                in_use: "open".into(), chosen: false, state: crate::record::Is::Attention, more: more.iter().cloned().collect() };
            let mut s = state.write().await;
            s.firewall = true;
            s.settings = vec![entry("8080/tcp away", &[]), entry("22/tcp", &[("for", "Remote login".into())])];
        }
        async fn keep_open(&self, _: &[String]) -> Result<(), crate::error::NizhodError> {
            self.0.fetch_add(100_000, Ordering::SeqCst);
            Ok(())
        }
        async fn close_ports(&self) -> Result<(), crate::error::NizhodError> {
            self.0.fetch_add(10_000, Ordering::SeqCst);
            Ok(())
        }
        async fn open_ports(&self) -> Result<(), crate::error::NizhodError> {
            self.0.fetch_add(1_000_000, Ordering::SeqCst);
            Ok(())
        }
    }
    #[async_trait::async_trait]
    impl crate::enforcers::AsyncEnforcer for FakeEnforcer {
        fn name(&self) -> &'static str {
            "hostname"
        }
        async fn enforce(&self) -> Result<(), crate::error::NizhodError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        async fn update_state(&self, state: &crate::state::SharedState) {
            state.write().await.hostname_privacy = true;
        }
        async fn put_back(&self) -> Result<(), crate::error::NizhodError> {
            self.0.fetch_add(100, Ordering::SeqCst);
            Ok(())
        }
        async fn use_again(&self) -> Result<(), crate::error::NizhodError> {
            self.0.fetch_add(1000, Ordering::SeqCst);
            Ok(())
        }
    }

    /// A private bus with the rules a system bus has, the shipped file for nizhod, and the right
    /// for this test to own the name. `root` is written into the file in place of the user root.
    fn system_like_bus(tag: &str, me: &str, root: &str) -> (TestBus, String, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("nizhod-policy-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shipped = include_str!("../../org.nizho.nizhod.conf");
        assert_eq!(shipped.matches("<policy user=\"root\">").count(), 1);
        std::fs::write(dir.join("nizhod.conf"), shipped.replace("<policy user=\"root\">", &format!("<policy user=\"{root}\">"))).unwrap();
        std::fs::write(dir.join("bus.conf"), format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-BUS Bus Configuration 1.0//EN\" \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig><listen>unix:tmpdir={0}</listen>\n\
             <policy context=\"default\"><allow user=\"*\"/><deny own=\"*\"/><deny send_type=\"method_call\"/><allow send_type=\"signal\"/>\n\
             <allow send_requested_reply=\"true\" send_type=\"method_return\"/><allow send_requested_reply=\"true\" send_type=\"error\"/>\n\
             <allow receive_type=\"method_call\"/><allow receive_type=\"method_return\"/><allow receive_type=\"error\"/><allow receive_type=\"signal\"/>\n\
             <allow send_destination=\"org.freedesktop.DBus\"/></policy>\n\
             <policy user=\"{me}\"><allow own=\"org.nizho.nizhod\"/></policy>\n\
             <include>nizhod.conf</include></busconfig>\n", dir.display())).unwrap();
        let mut bus = TestBus(Command::new("dbus-daemon")
            .arg(format!("--config-file={}", dir.join("bus.conf").display())).args(["--nofork", "--print-address=1"])
            .env_remove("XDG_RUNTIME_DIR").stdout(Stdio::piped()).spawn().expect("private test bus"));
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().unwrap()).read_line(&mut address).unwrap();
        (bus, address.trim().to_string(), dir)
    }

    #[tokio::test]
    async fn only_root_can_ask_for_a_recheck() {
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata("/proc/self").unwrap().uid();
        if uid == 0 { eprintln!("run by root: nothing to refuse"); return; }
        let me = uid.to_string();
        // The shipped file first. Then the same file with this user in root's place, so the bus
        // lets the call through and nizhod itself has to refuse it.
        for (tag, root, by_the_bus) in [("shipped", "root", true), ("passed", me.as_str(), false)] {
            let (bus, address, dir) = system_like_bus(tag, &me, root);
            let recheck = Arc::new(tokio::sync::Notify::new());
            let server = zbus::connection::Builder::address(address.as_str()).unwrap()
                .name("org.nizho.nizhod").unwrap()
                .serve_at("/org/nizho/nizhod", super::super::NizhodIface {
                    state: Arc::new(tokio::sync::RwLock::new(crate::state::NizhodState::default())),
                    enforcers: Arc::new(Vec::new()),
                    enforcement_lock: Arc::new(tokio::sync::Mutex::new(())),
                    authorization_lock: tokio::sync::Mutex::new(()),
                    recheck: recheck.clone(),
                }).unwrap().build().await.unwrap();
            let client = zbus::connection::Builder::address(address.as_str()).unwrap().build().await.unwrap();
            let call = |interface: &'static str, member: &'static str| {
                let client = client.clone();
                async move { client.call_method(Some("org.nizho.nizhod"), "/org/nizho/nizhod", Some(interface), member, &()).await }
            };
            let error = call("org.nizho.nizhod", "Recheck").await.unwrap_err().to_string();
            assert!(error.contains("org.freedesktop.DBus.Error.AccessDenied"), "{tag}: {error}");
            assert_eq!(error.contains("Only for the system itself"), !by_the_bus, "{tag}: {error}");
            // A call that names no interface is refused as well.
            let bare = client.call_method(Some("org.nizho.nizhod"), "/org/nizho/nizhod", None::<&str>, "Recheck", &()).await;
            assert!(bare.is_err(), "{tag}");
            // Nothing was asked for, and what everybody may do still works.
            assert!(tokio::time::timeout(Duration::from_millis(50), recheck.notified()).await.is_err(), "{tag}");
            assert!(call("org.freedesktop.DBus.Introspectable", "Introspect").await.is_ok(), "{tag}");
            drop((server, bus));
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[tokio::test]
    async fn checks_actual_caller_and_denies_challenge_or_missing_authority() {
        // An isolated bus and fake authority. No host bus or real enforcer runs.
        let mut bus = TestBus(
            Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .env_remove("XDG_RUNTIME_DIR")
                .stdout(Stdio::piped())
                .spawn()
                .expect("private test bus"),
        );
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let address = address.trim();
        assert!(
            !address.is_empty(),
            "private D-Bus socket could not be created"
        );
        let replies = Arc::new(Mutex::new(Replies::default()));
        let authority = zbus::connection::Builder::address(address)
            .unwrap()
            .name(AUTHORITY)
            .unwrap()
            .serve_at(PATH, Authority(replies.clone()))
            .unwrap()
            .build()
            .await
            .unwrap();
        let state = Arc::new(tokio::sync::RwLock::new(crate::state::NizhodState::default()));
        state.write().await.hostname_privacy = true;
        let mutations = Arc::new(AtomicU64::new(0));
        let server = zbus::connection::Builder::address(address)
            .unwrap()
            .name("org.nizho.nizhod")
            .unwrap()
            .serve_at(
                "/org/nizho/nizhod",
                super::super::NizhodIface {
                    state,
                    enforcers: Arc::new(vec![Box::new(FakeEnforcer(mutations.clone())), Box::new(FakeFirewall(mutations.clone()))]),
                    enforcement_lock: Arc::new(tokio::sync::Mutex::new(())),
                    authorization_lock: tokio::sync::Mutex::new(()),
                    recheck: Arc::new(tokio::sync::Notify::new()),
                },
            )
            .unwrap()
            .build()
            .await
            .unwrap();
        let client = zbus::connection::Builder::address(address)
            .unwrap()
            .build()
            .await
            .unwrap();
        let proxy = zbus::proxy::Builder::<zbus::Proxy<'_>>::new(&client)
            .destination("org.nizho.nizhod").unwrap()
            .path("/org/nizho/nizhod").unwrap()
            .interface("org.nizho.nizhod").unwrap()
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build().await.unwrap();
        // Read-only properties remain accessible without prompting.
        assert_eq!(proxy.get_property::<u8>("PrivacyScore").await.unwrap(), 0);
        assert_eq!(proxy.get_property::<u64>("LastCheck").await.unwrap(), 0);
        assert!(proxy.set_property("LastCheck", &123u64).await.is_err());
        assert!(replies.lock().unwrap().calls.is_empty());
        assert!(proxy.call::<_, _, ()>("EnforceAll", &()).await.is_err());
        assert_eq!(mutations.load(Ordering::SeqCst), 0);
        {
            let mut reply = replies.lock().unwrap();
            assert_eq!(
                reply.calls[0],
                (client.unique_name().unwrap().to_string(), ENFORCE.into(), 0)
            );
            reply.allow = true;
        }
        let result: Option<()> = proxy
            .call_with_flags(
                "EnforceAll",
                zbus::proxy::MethodFlags::AllowInteractiveAuth.into(),
                &(),
            )
            .await
            .unwrap();
        assert!(result.is_some());
        assert!(proxy.get_property::<u64>("LastCheck").await.unwrap() > 0);
        assert_eq!(mutations.load(Ordering::SeqCst), 1);
        assert_eq!(replies.lock().unwrap().calls[1].2, 1);
        // Putting a name back asks for its own permission, and only for the name.
        assert!(proxy.call::<_, _, ()>("PutBack", &("firewall",)).await.is_err());
        assert_eq!(replies.lock().unwrap().calls.len(), 2, "nobody is asked for something that cannot be done");
        replies.lock().unwrap().allow = false;
        assert!(proxy.call::<_, _, ()>("PutBack", &("hostname",)).await.is_err());
        assert_eq!(mutations.load(Ordering::SeqCst), 1);
        replies.lock().unwrap().allow = true;
        proxy.call::<_, _, ()>("PutBack", &("hostname",)).await.unwrap();
        assert_eq!(mutations.load(Ordering::SeqCst), 101);
        assert_eq!(replies.lock().unwrap().calls[3].1, PUT_BACK);
        proxy.call::<_, _, ()>("UseAgain", &("hostname",)).await.unwrap();
        // The name was an administrator's choice; the others belong to the person at the computer.
        proxy.call::<_, _, ()>("Forget", &("hostname", "")).await.unwrap();
        proxy.call::<_, _, ()>("Forget", &("dns", "wlan0")).await.unwrap();
        replies.lock().unwrap().allow = false;
        for of in [("hostname", ""), ("dns", "wlan0")] { assert!(proxy.call::<_, _, ()>("Forget", &of).await.is_err()); }
        replies.lock().unwrap().allow = true;
        assert_eq!(mutations.load(Ordering::SeqCst), 1101);
        assert_eq!(replies.lock().unwrap().calls[4..].iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), [PUT_BACK, PUT_BACK, FORGET, PUT_BACK, FORGET]);
        // Closing a port asks for a permission of its own.
        replies.lock().unwrap().allow = false;
        assert!(proxy.call::<_, _, ()>("ClosePorts", &()).await.is_err());
        assert_eq!(mutations.load(Ordering::SeqCst), 1101);
        replies.lock().unwrap().allow = true;
        proxy.call::<_, _, ()>("ClosePorts", &()).await.unwrap();
        assert_eq!(mutations.load(Ordering::SeqCst), 11_101);
        assert!(replies.lock().unwrap().calls[9..].iter().all(|c| c.1 == PORTS));
        // Only a port that is shown and asked about can be kept open, and nobody is asked for another.
        let asked = replies.lock().unwrap().calls.len();
        for no in [vec![], vec!["22/tcp"], vec!["8080/tcp away", "1/tcp away"]] { assert!(proxy.call::<_, _, ()>("KeepOpen", &(no,)).await.is_err()); }
        assert_eq!(replies.lock().unwrap().calls.len(), asked);
        replies.lock().unwrap().allow = false;
        assert!(proxy.call::<_, _, ()>("KeepOpen", &(vec!["8080/tcp away"],)).await.is_err());
        assert_eq!(mutations.load(Ordering::SeqCst), 11_101);
        replies.lock().unwrap().allow = true;
        proxy.call::<_, _, ()>("KeepOpen", &(vec!["8080/tcp away"],)).await.unwrap();
        assert_eq!((mutations.load(Ordering::SeqCst), replies.lock().unwrap().calls.last().unwrap().1.as_str()), (111_101, PORTS));
        // Opening one again asks each time too.
        replies.lock().unwrap().allow = false;
        assert!(proxy.call::<_, _, ()>("OpenPorts", &()).await.is_err());
        assert_eq!(mutations.load(Ordering::SeqCst), 111_101);
        replies.lock().unwrap().allow = true;
        proxy.call::<_, _, ()>("OpenPorts", &()).await.unwrap();
        assert_eq!((mutations.load(Ordering::SeqCst), replies.lock().unwrap().calls.last().unwrap().1.as_str()), (1_111_101, PORTS));
        mutations.store(101, Ordering::SeqCst);
        let policy = include_str!("../../org.nizho.nizhod.policy");
        for action in [ENFORCE, PUT_BACK, FORGET, PORTS] { assert!(policy.contains(&format!("<action id=\"{action}\">"))); }
        assert_eq!(policy.matches("<allow_active>auth_admin</allow_active>").count(), 3, "asked every time");
        // "Keep open" changes no port, so the question does not say so.
        assert!(policy.contains("<message>Administrator authentication is required to decide which open ports stay open.</message>") && !policy.contains("change which ports"));
        replies.lock().unwrap().delay = Duration::from_millis(100);
        assert!(check_sender(
            &server,
            client.unique_name().unwrap().as_str(),
            ENFORCE,
            true,
            Duration::from_millis(5)
        )
        .await
        .is_err());
        assert_eq!(replies.lock().unwrap().cancelled, 1);
        authority.close().await.unwrap();
        assert!(proxy.call::<_, _, ()>("EnforceAll", &()).await.is_err());
        assert_eq!(mutations.load(Ordering::SeqCst), 101);
        drop(server);
    }
}
