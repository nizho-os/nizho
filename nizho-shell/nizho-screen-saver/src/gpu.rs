//! Which card KWin draws with, asked of KWin itself (linux-dmabuf's "main device").

use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_registry;
use wayland_client::{event_created_child, Connection, Dispatch, QueueHandle};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_feedback_v1::{self as feedback, ZwpLinuxDmabufFeedbackV1};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::{self as dmabuf, ZwpLinuxDmabufV1};

#[derive(Default)]
struct Ask {
    device: Option<u64>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Ask {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for Ask {
    fn event(_: &mut Self, _: &ZwpLinuxDmabufV1, _: dmabuf::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    event_created_child!(Ask, ZwpLinuxDmabufV1, []);
}

impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Ask {
    fn event(state: &mut Self, _: &ZwpLinuxDmabufFeedbackV1, event: feedback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        // The table of formats comes as a file descriptor; dropping the event closes it.
        if let feedback::Event::MainDevice { device } = event {
            state.device = device.try_into().ok().map(u64::from_ne_bytes);
        }
    }
}

/// The kernel driver of KWin's main device ("amdgpu", "i915", "nvidia" ...). Blocks on the
/// compositor, so the caller puts a time limit around it.
pub fn compositor_driver() -> Option<String> {
    let connection = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Ask>(&connection).ok()?;
    let handle = queue.handle();
    let buffers: ZwpLinuxDmabufV1 = globals.bind(&handle, 4..=4, ()).ok()?;
    let _feedback = buffers.get_default_feedback(&handle, ());
    let mut ask = Ask::default();
    queue.roundtrip(&mut ask).ok()?;
    let device = ask.device?;
    let link = format!("/sys/dev/char/{}:{}/device/driver", libc::major(device), libc::minor(device));
    Some(std::fs::read_link(link).ok()?.file_name()?.to_str()?.to_string())
}
