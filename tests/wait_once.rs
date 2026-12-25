//! This is not a unit test because those run in parallel, and all of them share the X server's
//! selections.
#![cfg(all(unix, not(any(target_os = "macos", target_os = "android", target_os = "emscripten"))))]

use arboard::{Clipboard, SetExtLinux};
use std::{sync::mpsc, thread, time::Duration};
use x11rb::{
	connection::Connection,
	protocol::{
		xproto::{Atom, AtomEnum, ConnectionExt, CreateWindowAux, Window, WindowClass},
		Event,
	},
	rust_connection::RustConnection,
	COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE,
};

/// Another application, which pastes from the clipboard.
struct Client {
	conn: RustConnection,
	window: Window,
	clipboard: Atom,
}

impl Client {
	fn new() -> Self {
		let (conn, screen) = x11rb::connect(None).unwrap();
		let root = conn.setup().roots[screen].root;
		let window = conn.generate_id().unwrap();
		conn.create_window(
			COPY_DEPTH_FROM_PARENT,
			window,
			root,
			0,
			0,
			1,
			1,
			0,
			WindowClass::COPY_FROM_PARENT,
			COPY_FROM_PARENT,
			&CreateWindowAux::new(),
		)
		.unwrap();
		let clipboard = conn.intern_atom(false, b"CLIPBOARD").unwrap().reply().unwrap().atom;
		Self { conn, window, clipboard }
	}

	fn owner(&self) -> Window {
		self.conn.get_selection_owner(self.clipboard).unwrap().reply().unwrap().owner
	}

	/// Returns `None` if the clipboard's owner refused the request.
	fn request(&self, target: &str) -> Option<Vec<u8>> {
		let target = self.conn.intern_atom(false, target.as_bytes()).unwrap().reply().unwrap().atom;
		let property = AtomEnum::PRIMARY;
		self.conn
			.convert_selection(self.window, self.clipboard, target, property, CURRENT_TIME)
			.unwrap();
		self.conn.flush().unwrap();

		loop {
			if let Event::SelectionNotify(event) = self.conn.wait_for_event().unwrap() {
				if event.property == NONE {
					return None;
				}
				let reply = self
					.conn
					.get_property(true, self.window, property, AtomEnum::ANY, 0, u32::MAX / 4)
					.unwrap()
					.reply()
					.unwrap();
				return Some(reply.value);
			}
		}
	}
}

#[test]
fn x11_wait_once_ends_when_the_contents_are_served() {
	// Use X11 even if the Wayland backend is enabled.
	std::env::remove_var("WAYLAND_DISPLAY");

	let text = "waiting to be pasted";
	let client = Client::new();
	let previous_owner = client.owner();

	let (sender, finished) = mpsc::channel();
	let setter = thread::spawn(move || {
		let mut clipboard = Clipboard::new().unwrap();
		clipboard.set().wait_once().exclude_from_history().text(text).unwrap();
		sender.send(()).unwrap();
	});
	while [NONE, previous_owner].contains(&client.owner()) {
		thread::sleep(Duration::from_millis(5));
	}

	// The list of targets, the history exclusion hint, and a format that isn't offered.
	for (target, offered) in
		[("TARGETS", true), ("x-kde-passwordManagerHint", true), ("image/png", false)]
	{
		assert_eq!(client.request(target).is_some(), offered);
		assert!(
			finished.recv_timeout(Duration::from_millis(200)).is_err(),
			"stopped waiting after a request for {target}",
		);
	}

	assert_eq!(client.request("UTF8_STRING").as_deref(), Some(text.as_bytes()));
	finished.recv_timeout(Duration::from_secs(5)).unwrap();
	setter.join().unwrap();
}
