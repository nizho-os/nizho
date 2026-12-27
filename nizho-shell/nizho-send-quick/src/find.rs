//! Finding the phone that scanned the code.
//!
//! The phone that opens the code's link starts to announce a Quick Share service by mDNS, with
//! the code's mark in it (`key`). This module asks the network card's own network for that
//! service, reads the answers and says which device answered our code.
//!
//! ```text
//! we ask   PTR _FC9F5ED42C8A._tcp.local            to 224.0.0.251:5353, from port 5353
//! phone    PTR  service  -> INSTANCE.service
//!          SRV  INSTANCE -> port, HOST
//!          TXT  INSTANCE -> n=base64url(endpoint info with the mark)
//!          A    HOST     -> address
//! ```
//!
//! Two UDP sockets on one card. One hears: it is bound to the group address 224.0.0.251 port
//! 5353, so the kernel gives it only packets sent to the group, and nothing sent to this
//! computer's own address reaches it. One asks: it is connected to the group and can send
//! nowhere else. Its questions leave from port 5353, so answers come to the group, as the
//! firewall rule expects. No TCP port is opened here or anywhere.
//!
//! An answer counts only if all of this holds:
//! - it came from port 5353 of an address in the card's network that is not ours;
//! - SRV, TXT and A came from that same address, and the A record names that same address;
//! - the port is 1024 or higher;
//! - the endpoint info carries our mark, or a name sealed with our code's key.
//!
//! The first such device is remembered. For 2 more seconds a second one may show itself: another
//! address with our mark. Then the result is `Two` and the caller sends nothing. The same address
//! under a new name or port is the same phone, which announced itself again (it was scanned
//! twice, or its settings changed): its newest announcement counts. Being found proves nothing about a device: anyone who saw the screen,
//! or heard a visible phone repeat the mark, can answer. The digits decide (`gate`).

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::time::Duration;

use crate::clock::Moment;

use crate::dns::{self, Data, Name};
use crate::key::{Announced, Code};
use crate::talk::poll;
use crate::{b64, limits};

pub const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const PORT: u16 = 5353;
/// SHA-256("NearbySharing"), its first 6 bytes in hex.
const SERVICE: &[&[u8]] = &[b"_FC9F5ED42C8A", b"_tcp", b"local"];

/// The network card the code is shown for.
#[derive(Clone, Copy)]
pub struct Card {
    pub index: u32,
    pub address: Ipv4Addr,
    /// The length of the network part: 24 for 192.168.1.0/24.
    pub prefix: u8,
}

impl Card {
    /// Is this another device's address in the card's network?
    pub fn neighbour(&self, address: Ipv4Addr) -> bool {
        if self.prefix == 0 || self.prefix > 30 {
            return false;
        }
        let mask = u32::MAX << (32 - self.prefix);
        let (ours, theirs) = (u32::from(self.address), u32::from(address));
        let host = theirs & !mask;
        ours & mask == theirs & mask && theirs != ours && host != 0 && host != !mask
    }

    /// May the window connect to this? The search checks the same, but the window must not
    /// take a stranger's address from a program that read strangers' packets.
    pub fn allows(&self, phone: &Phone) -> bool {
        self.neighbour(phone.address) && phone.port >= 1024
    }

    /// The card's number, first IPv4 address and network, from the kernel.
    pub fn named(name: &str) -> std::io::Result<Card> {
        let bad = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
        let c_name = std::ffi::CString::new(name).map_err(|_| bad())?;
        // SAFETY: a valid C string.
        let index = unsafe { libc::if_nametoindex(c_name.as_ptr()) };
        if index == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: getifaddrs fills `list`, which is freed below on every path.
        if unsafe { libc::getifaddrs(&mut list) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut found = None;
        let mut at = list;
        while !at.is_null() && found.is_none() {
            // SAFETY: `at` is a non-null entry of the list getifaddrs returned.
            let entry = unsafe { &*at };
            at = entry.ifa_next;
            if entry.ifa_addr.is_null() || entry.ifa_netmask.is_null() || entry.ifa_name.is_null() {
                continue;
            }
            // SAFETY: the name is a C string owned by the list; the family field is valid for any
            // address, and an AF_INET address and its mask are sockaddr_in.
            unsafe {
                if std::ffi::CStr::from_ptr(entry.ifa_name) != c_name.as_c_str() || (*entry.ifa_addr).sa_family != libc::AF_INET as libc::sa_family_t {
                    continue;
                }
                let address = (*(entry.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr;
                let mask = (*(entry.ifa_netmask as *const libc::sockaddr_in)).sin_addr.s_addr;
                let mask = u32::from_be(mask);
                if mask.leading_ones() + mask.trailing_zeros() == 32 {
                    found = Some(Card { index, address: Ipv4Addr::from(u32::from_be(address)), prefix: mask.leading_ones() as u8 });
                }
            }
        }
        // SAFETY: the list from getifaddrs, freed once.
        unsafe { libc::freeifaddrs(list) };
        found.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::AddrNotAvailable))
    }
}

/// The device to connect to. Its name is for the window; printing this shows nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct Phone {
    pub address: Ipv4Addr,
    pub port: u16,
    pub name: Option<String>,
}

impl std::fmt::Debug for Phone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Phone(hidden)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// One device answered the code, and no second one in the 2 seconds after it.
    One(Phone),
    /// Two devices (two addresses) answered the same code. Send nothing.
    Two,
    /// Nobody answered while the code was shown.
    Nobody,
    /// Stopped by the caller.
    Stopped,
    /// The socket failed.
    Failed,
}

pub enum Next {
    /// Send this question to the group now, then ask again.
    Ask(Vec<u8>),
    /// Nothing to do before this moment, unless a packet comes.
    Wait(Moment),
    Done(Outcome),
}

struct Instance {
    name: Name,
    srv: Option<(u16, Name)>,
    info: Option<Vec<u8>>,
}

struct Device {
    address: Ipv4Addr,
    instances: Vec<Instance>,
    /// The names this device gives to the address it speaks from. A phone can have more
    /// addresses than one and announces them all; the others are of no use here.
    hosts: Vec<Name>,
}

/// Adds to a list with a limit. The oldest entry makes room, so that nothing a stranger (or the
/// phone itself, under earlier names) filled the list with can keep the phone out.
fn keep<T>(list: &mut Vec<T>, most: usize, new: T) {
    if list.len() >= most {
        list.remove(0);
    }
    list.push(new);
}

/// Where an instance of our service is kept for a device.
fn place_of(instances: &mut Vec<Instance>, service: &Name, name: &Name) -> Option<usize> {
    name.child_of(service)?;
    if let Some(at) = instances.iter().position(|i| i.name == *name) {
        // Heard again: the newest stands last.
        let known = instances.remove(at);
        instances.push(known);
        return Some(instances.len() - 1);
    }
    keep(instances, limits::PER_DEVICE, Instance { name: name.clone(), srv: None, info: None });
    Some(instances.len() - 1)
}

/// The search, without a socket: packets in, questions out. `run` drives it.
pub struct Finder {
    code: Code,
    card: Card,
    service: Name,
    end: Moment,
    devices: Vec<Device>,
    found: Option<(Phone, Moment)>,
    two: bool,
    asked: u32,
    quick: u32,
    ask_at: Moment,
}

impl Finder {
    /// `time` is how long to look: at most 10 minutes.
    pub fn new(code: Code, card: Card, now: Moment, time: Duration) -> Finder {
        Finder {
            code,
            card,
            service: Name::from_labels(SERVICE).expect("a fixed name"),
            end: now + time.min(limits::CODE),
            devices: Vec::new(),
            found: None,
            two: false,
            asked: 0,
            quick: 0,
            ask_at: now,
        }
    }

    /// One packet that arrived on the socket.
    pub fn packet(&mut self, data: &[u8], from: SocketAddrV4, now: Moment) {
        if from.port() != PORT || !self.card.neighbour(*from.ip()) || self.two {
            return;
        }
        let Some(packet) = dns::parse(data) else { return };
        if !packet.response {
            return;
        }
        let place = match self.devices.iter().position(|d| d.address == *from.ip()) {
            Some(place) => place,
            None => {
                // Only a device that says something about our service is worth a place.
                let about_us = packet.records.iter().any(|r| r.name == self.service || r.name.child_of(&self.service).is_some());
                if !about_us {
                    return;
                }
                keep(&mut self.devices, limits::DEVICES, Device { address: *from.ip(), instances: Vec::new(), hosts: Vec::new() });
                self.devices.len() - 1
            }
        };
        let service = &self.service;
        let device = &mut self.devices[place];
        let mut hosts = Vec::new();
        for record in packet.records {
            // A time to live of 0 says "this is gone".
            if record.ttl == 0 {
                let gone = if let Data::Ptr(target) = &record.data { target } else { &record.name };
                device.instances.retain(|i| i.name != *gone);
                continue;
            }
            match record.data {
                Data::Ptr(target) if record.name == *service => {
                    place_of(&mut device.instances, service, &target);
                }
                Data::Srv { port, target } => {
                    if let Some(at) = place_of(&mut device.instances, service, &record.name) {
                        device.instances[at].srv = Some((port, target));
                    }
                }
                Data::Txt(Some(value)) => {
                    if let (Some(at), Some(info)) = (place_of(&mut device.instances, service, &record.name), b64::decode(&value, limits::ENDPOINT_INFO)) {
                        device.instances[at].info = Some(info);
                    }
                }
                Data::A(address) if address == device.address => hosts.push(record.name),
                _ => {}
            }
        }
        for host in hosts {
            if !device.hosts.contains(&host) {
                keep(&mut device.hosts, limits::PER_DEVICE, host);
            }
        }
        // Does this device now answer our code, completely? The newest place in the list last.
        for instance in &device.instances {
            let (Some((port, target)), Some(info)) = (&instance.srv, &instance.info) else { continue };
            let Some(scanned) = Announced::parse(info).and_then(|info| self.code.answered_by(&info)) else { continue };
            if !device.hosts.contains(target) || *port < 1024 {
                continue;
            }
            let phone = Phone { address: device.address, port: *port, name: scanned.name };
            match &mut self.found {
                None => self.found = Some((phone, now)),
                Some((first, _)) if first.address == phone.address => *first = phone,
                Some(_) => self.two = true,
            }
        }
    }

    /// What to do now.
    pub fn next(&mut self, now: Moment) -> Next {
        if self.two {
            return Next::Done(Outcome::Two);
        }
        let mut wait = self.end;
        if let Some((phone, at)) = &self.found {
            if now >= *at + limits::SECOND_DEVICE {
                return Next::Done(Outcome::One(phone.clone()));
            }
            wait = *at + limits::SECOND_DEVICE;
        } else if now >= self.end {
            return Next::Done(Outcome::Nobody);
        }
        if self.asked >= limits::QUESTIONS {
            return Next::Wait(wait);
        }
        if now < self.ask_at {
            return Next::Wait(wait.min(self.ask_at));
        }
        // Always: who offers the service? And what is missing of those we know in part, the
        // newest first, as far as one packet goes.
        let mut wanted: Vec<(&Name, u16)> = Vec::new();
        for device in self.devices.iter().rev() {
            for instance in device.instances.iter().rev() {
                if instance.srv.is_none() {
                    wanted.push((&instance.name, dns::SRV));
                }
                if instance.info.is_none() {
                    wanted.push((&instance.name, dns::TXT));
                }
                if let Some((_, target)) = &instance.srv {
                    if !device.hosts.contains(target) {
                        wanted.push((target, dns::A));
                    }
                }
            }
        }
        let mut asked: Vec<(&Name, u16)> = vec![(&self.service, dns::PTR)];
        let mut size = 12 + self.service.question_size();
        for question in wanted {
            size += question.0.question_size();
            if size > limits::QUESTION_PACKET {
                break;
            }
            asked.push(question);
        }
        self.asked += 1;
        // Quickly at first and while something is half known, then every 3 seconds. The quick
        // ones are counted: a device that never tells the rest must not use up the questions.
        let quick = self.asked <= 3 || (asked.len() > 1 && self.quick < limits::QUICK_QUESTIONS);
        self.quick += quick as u32;
        self.ask_at = now + Duration::from_secs(if quick { 1 } else { 3 });
        Next::Ask(dns::question(&asked))
    }
}

fn set<T>(socket: &impl AsRawFd, level: libc::c_int, option: libc::c_int, value: &T) -> std::io::Result<()> {
    // SAFETY: `value` is a live reference and its size is given with it.
    let done = unsafe { libc::setsockopt(socket.as_raw_fd(), level, option, (value as *const T).cast(), std::mem::size_of::<T>() as libc::socklen_t) };
    if done == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

fn membership(card: &Card) -> libc::ip_mreqn {
    libc::ip_mreqn {
        imr_multiaddr: libc::in_addr { s_addr: u32::from(GROUP).to_be() },
        imr_address: libc::in_addr { s_addr: 0 },
        imr_ifindex: card.index as libc::c_int,
    }
}

/// The two sockets of a search on one card. The window makes them and hands them to the program
/// that runs `run`; that program opens nothing itself.
pub struct Sockets {
    /// Bound to the group address: hears the group, and nothing sent to this computer alone.
    pub hear: UdpSocket,
    /// Connected to the group: can send nowhere else, and hears nothing (packets from a group
    /// address do not exist). So the program that reads strangers' packets needs no right to
    /// name an address to send to.
    pub ask: UdpSocket,
}

fn bound(card_name: &str, address: Ipv4Addr) -> std::io::Result<OwnedFd> {
    // SAFETY: plain socket(2); the result is checked and owned from here on.
    let raw = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    if raw < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: a descriptor this function just got and nobody else holds.
    let socket = unsafe { OwnedFd::from_raw_fd(raw) };
    // Other programs (avahi, KDE Connect) hold the same port, and each gets its own copy of group
    // packets. Some of them allow it with one of these options and some with the other.
    set(&socket, libc::SOL_SOCKET, libc::SO_REUSEADDR, &1i32)?;
    set(&socket, libc::SOL_SOCKET, libc::SO_REUSEPORT, &1i32)?;
    // Only this card: what arrives on another one never reaches the socket.
    let name = card_name.as_bytes();
    // SAFETY: the pointer and length describe `name`.
    if unsafe { libc::setsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE, name.as_ptr().cast(), name.len() as libc::socklen_t) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let at = libc::sockaddr_in {
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: PORT.to_be(),
        sin_addr: libc::in_addr { s_addr: u32::from(address).to_be() },
        sin_zero: [0; 8],
    };
    // SAFETY: a sockaddr_in with its own size.
    if unsafe { libc::bind(socket.as_raw_fd(), (&at as *const libc::sockaddr_in).cast(), std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(socket)
}

/// Opens both sockets. Needs no privilege.
pub fn open(card_name: &str) -> std::io::Result<(Sockets, Card)> {
    let card = Card::named(card_name)?;
    let group = membership(&card);
    let hear = bound(card_name, GROUP)?;
    set(&hear, libc::IPPROTO_IP, libc::IP_ADD_MEMBERSHIP, &group)?;
    // Only groups this socket joined, not every group some program on the computer joined.
    set(&hear, libc::IPPROTO_IP, libc::IP_MULTICAST_ALL, &0i32)?;
    let ask = bound(card_name, card.address)?;
    set(&ask, libc::IPPROTO_IP, libc::IP_MULTICAST_IF, &group)?;
    // mDNS packets carry 255 (RFC 6762, 11) and do not come back to their sender.
    set(&ask, libc::IPPROTO_IP, libc::IP_MULTICAST_TTL, &255i32)?;
    set(&ask, libc::IPPROTO_IP, libc::IP_MULTICAST_LOOP, &0i32)?;
    let ask = UdpSocket::from(ask);
    ask.connect(SocketAddrV4::new(GROUP, PORT))?;
    Ok((Sockets { hear: UdpSocket::from(hear), ask }, card))
}

/// Leaves the group and joins it again, so that the access point hears a fresh report. Fails
/// only if the socket is not in the group afterwards.
fn join_again(socket: &UdpSocket, card: &Card) -> std::io::Result<()> {
    let group = membership(card);
    let _ = set(socket, libc::IPPROTO_IP, libc::IP_DROP_MEMBERSHIP, &group);
    match set(socket, libc::IPPROTO_IP, libc::IP_ADD_MEMBERSHIP, &group) {
        Err(e) if e.raw_os_error() == Some(libc::EADDRINUSE) => Ok(()),
        other => other,
    }
}

/// Looks until the search is done, or until `caller` has something to say or is gone.
pub fn run(sockets: &Sockets, card: &Card, finder: &mut Finder, caller: BorrowedFd<'_>) -> Outcome {
    let mut joined = Moment::now();
    let mut unsent = 0;
    // One byte more than the limit, to tell a packet of exactly 9,000 bytes from a longer one.
    let mut buffer = vec![0u8; limits::ANNOUNCEMENT + 1];
    loop {
        let now = Moment::now();
        if now.since(joined) >= limits::JOIN_AGAIN {
            if join_again(&sockets.hear, card).is_err() {
                return Outcome::Failed;
            }
            joined = now;
        }
        let until = match finder.next(now) {
            Next::Done(outcome) => return outcome,
            Next::Ask(question) => {
                // Wi-Fi drops for a second or two; a card that stays down ends the search.
                unsent = if sockets.ask.send(&question).is_ok() { 0 } else { unsent + 1 };
                if unsent >= limits::UNSENT {
                    return Outcome::Failed;
                }
                continue;
            }
            Next::Wait(until) => until,
        };
        let wait = until.min(joined + limits::JOIN_AGAIN).since(now);
        let Ok([person, network]) = poll((caller, libc::POLLIN), (sockets.hear.as_fd(), libc::POLLIN), wait) else { return Outcome::Failed };
        if person != 0 {
            return Outcome::Stopped;
        }
        if network == 0 {
            continue;
        }
        match sockets.hear.recv_from(&mut buffer) {
            Ok((length, std::net::SocketAddr::V4(from))) if length <= limits::ANNOUNCEMENT => finder.packet(&buffer[..length], from, Moment::now()),
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted | std::io::ErrorKind::NetworkDown) => {}
            Err(_) => return Outcome::Failed,
        }
    }
}
