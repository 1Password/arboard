use std::{
	borrow::Cow,
	io::{ErrorKind, Read},
	os::fd::AsFd,
	path::{Path, PathBuf},
	time::{Duration, Instant},
};

use rustix::{
	event::{poll, PollFd, PollFlags, Timespec},
	io::Errno,
};
use wl_clipboard_rs::{
	copy::{self, Error as CopyError, MimeSource, MimeType, Options, ServeRequests, Source},
	paste::{self, get_contents, Error as PasteError, Seat},
	utils::is_primary_selection_supported,
};

#[cfg(feature = "image-data")]
use super::encode_as_png;
use super::{
	gnome_copied_files_from_uri_list, into_unknown, paths_from_uri_list, paths_to_uri_list,
	LinuxClipboardKind, WaitConfig, GNOME_COPIED_FILES_MIME, KDE_EXCLUSION_HINT,
	KDE_EXCLUSION_MIME, URI_LIST_MIME,
};
use crate::common::Error;
#[cfg(feature = "image-data")]
use crate::common::ImageData;

#[cfg(feature = "image-data")]
const MIME_PNG: &str = "image/png";

// The owner may need several seconds before it sends anything, for example to encode a large image.
const READ_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct Clipboard {}

impl TryInto<copy::ClipboardType> for LinuxClipboardKind {
	type Error = Error;

	fn try_into(self) -> Result<copy::ClipboardType, Self::Error> {
		match self {
			LinuxClipboardKind::Clipboard => Ok(copy::ClipboardType::Regular),
			LinuxClipboardKind::Primary => Ok(copy::ClipboardType::Primary),
			LinuxClipboardKind::Secondary => Err(Error::ClipboardNotSupported),
		}
	}
}

impl TryInto<paste::ClipboardType> for LinuxClipboardKind {
	type Error = Error;

	fn try_into(self) -> Result<paste::ClipboardType, Self::Error> {
		match self {
			LinuxClipboardKind::Clipboard => Ok(paste::ClipboardType::Regular),
			LinuxClipboardKind::Primary => Ok(paste::ClipboardType::Primary),
			LinuxClipboardKind::Secondary => Err(Error::ClipboardNotSupported),
		}
	}
}

fn add_clipboard_exclusions(exclude_from_history: bool, sources: &mut Vec<MimeSource>) {
	if exclude_from_history {
		sources.push(MimeSource {
			source: Source::Bytes(Box::from(KDE_EXCLUSION_HINT)),
			mime_type: MimeType::Specific(String::from(KDE_EXCLUSION_MIME)),
		});
	}
}

fn options(wait: WaitConfig, selection: LinuxClipboardKind) -> Result<Options, Error> {
	let mut opts = Options::new();
	opts.foreground(matches!(wait, WaitConfig::Forever));
	if matches!(wait, WaitConfig::Once) {
		opts.serve_requests(ServeRequests::Only(1));
	}
	opts.clipboard(selection.try_into()?);
	Ok(opts)
}

fn handle_copy_error(e: copy::Error) -> Error {
	match e {
		CopyError::PrimarySelectionUnsupported => Error::ClipboardNotSupported,
		other => into_unknown(other),
	}
}

fn handle_paste_error(e: paste::Error) -> Error {
	match e {
		PasteError::PrimarySelectionUnsupported => Error::ClipboardNotSupported,
		other => into_unknown(other),
	}
}

/// Reads until the owner closes its end of the pipe.
///
/// An owner that hangs never does that, so this gives up once nothing has arrived for `timeout`.
/// Every chunk restarts the timeout, so large contents aren't cut off while data keeps coming.
fn read_to_end(mut pipe: impl Read + AsFd, timeout: Duration) -> Result<Vec<u8>, Error> {
	let mut contents = Vec::new();
	let mut chunk = vec![0; 64 * 1024];
	let mut deadline = Instant::now() + timeout;

	loop {
		let remaining = deadline.saturating_duration_since(Instant::now());
		let remaining = Timespec::try_from(remaining).map_err(into_unknown)?;
		match poll(&mut [PollFd::new(&pipe, PollFlags::IN)], Some(&remaining)) {
			Ok(0) => {
				return Err(Error::unknown("The clipboard owner stopped responding during a read"))
			}
			Ok(_) => {}
			Err(Errno::INTR) => continue,
			Err(e) => return Err(into_unknown(e)),
		}

		match pipe.read(&mut chunk) {
			Ok(0) => return Ok(contents),
			Ok(length) => contents.extend_from_slice(&chunk[..length]),
			Err(e) if e.kind() == ErrorKind::Interrupted => continue,
			Err(e) => return Err(into_unknown(e)),
		}
		deadline = Instant::now() + timeout;
	}
}

fn handle_clipboard_read<T, F: FnOnce(Vec<u8>) -> Result<T, Error>>(
	selection: LinuxClipboardKind,
	mime: paste::MimeType,
	into_requested_data: F,
) -> Result<T, Error> {
	let result = get_contents(selection.try_into()?, Seat::Unspecified, mime);
	match result {
		Ok((pipe, _)) => into_requested_data(read_to_end(pipe, READ_TIMEOUT)?),
		Err(PasteError::ClipboardEmpty) | Err(PasteError::NoMimeType) => {
			Err(Error::ContentNotAvailable)
		}
		Err(err) => Err(handle_paste_error(err)),
	}
}

impl Clipboard {
	pub(crate) fn new() -> Result<Self, Error> {
		// Check if it's possible to communicate with the wayland compositor
		match is_primary_selection_supported() {
			// We don't care if the primary clipboard is supported or not, `wl-clipboard-rs` will fail
			// if not and we don't want to duplicate more of their logic.
			Ok(_) => Ok(Self {}),
			Err(e) => Err(into_unknown(e)),
		}
	}

	pub(crate) fn clear(&mut self, selection: LinuxClipboardKind) -> Result<(), Error> {
		let selection = selection.try_into()?;
		copy::clear(selection, copy::Seat::All).map_err(handle_copy_error)
	}

	pub(crate) fn get_text(&mut self, selection: LinuxClipboardKind) -> Result<String, Error> {
		handle_clipboard_read(selection, paste::MimeType::Text, |contents| {
			String::from_utf8(contents).map_err(|_| Error::ConversionFailure)
		})
	}

	pub(crate) fn set_text(
		&self,
		text: Cow<'_, str>,
		selection: LinuxClipboardKind,
		wait: WaitConfig,
		exclude_from_history: bool,
	) -> Result<(), Error> {
		let opts = options(wait, selection)?;
		let mut sources = Vec::with_capacity(if exclude_from_history { 2 } else { 1 });

		sources.push(MimeSource {
			source: Source::Bytes(text.into_owned().into_bytes().into_boxed_slice()),
			mime_type: MimeType::Text,
		});

		add_clipboard_exclusions(exclude_from_history, &mut sources);

		opts.copy_multi(sources).map_err(handle_copy_error)
	}

	pub(crate) fn get_html(&mut self, selection: LinuxClipboardKind) -> Result<String, Error> {
		handle_clipboard_read(selection, paste::MimeType::Specific("text/html"), |contents| {
			String::from_utf8(contents).map_err(|_| Error::ConversionFailure)
		})
	}

	pub(crate) fn set_html(
		&self,
		html: Cow<'_, str>,
		alt: Option<Cow<'_, str>>,
		selection: LinuxClipboardKind,
		wait: WaitConfig,
		exclude_from_history: bool,
	) -> Result<(), Error> {
		let opts = options(wait, selection)?;
		let mut sources = {
			let cap = [true, alt.is_some(), exclude_from_history]
				.map(|v| usize::from(v as u8))
				.iter()
				.sum();
			Vec::with_capacity(cap)
		};

		if let Some(alt) = alt {
			sources.push(MimeSource {
				source: Source::Bytes(alt.into_owned().into_bytes().into_boxed_slice()),
				mime_type: MimeType::Text,
			});
		}

		sources.push(MimeSource {
			source: Source::Bytes(html.into_owned().into_bytes().into_boxed_slice()),
			mime_type: MimeType::Specific(String::from("text/html")),
		});

		add_clipboard_exclusions(exclude_from_history, &mut sources);

		opts.copy_multi(sources).map_err(handle_copy_error)
	}

	#[cfg(feature = "image-data")]
	pub(crate) fn get_image(
		&mut self,
		selection: LinuxClipboardKind,
	) -> Result<ImageData<'static>, Error> {
		use std::io::Cursor;

		handle_clipboard_read(selection, paste::MimeType::Specific(MIME_PNG), |buffer| {
			let image = image::io::Reader::new(Cursor::new(buffer))
				.with_guessed_format()
				.map_err(|_| Error::ConversionFailure)?
				.decode()
				.map_err(|_| Error::ConversionFailure)?;
			let image = image.into_rgba8();

			Ok(ImageData {
				width: image.width() as usize,
				height: image.height() as usize,
				bytes: image.into_raw().into(),
			})
		})
	}

	#[cfg(feature = "image-data")]
	pub(crate) fn set_image(
		&mut self,
		image: ImageData,
		selection: LinuxClipboardKind,
		wait: WaitConfig,
		exclude_from_history: bool,
	) -> Result<(), Error> {
		let opts = options(wait, selection)?;
		let image = encode_as_png(&image)?;

		let mut sources = Vec::with_capacity(if exclude_from_history { 2 } else { 1 });

		sources.push(MimeSource {
			source: Source::Bytes(image.into()),
			mime_type: MimeType::Specific(String::from(MIME_PNG)),
		});

		add_clipboard_exclusions(exclude_from_history, &mut sources);

		opts.copy_multi(sources).map_err(handle_copy_error)
	}

	pub(crate) fn get_file_list(
		&mut self,
		selection: LinuxClipboardKind,
	) -> Result<Vec<PathBuf>, Error> {
		let read_file_list = |contents| Ok(paths_from_uri_list(contents));
		match handle_clipboard_read(
			selection,
			paste::MimeType::Specific(URI_LIST_MIME),
			read_file_list,
		) {
			Ok(paths) => Ok(paths),
			Err(Error::ContentNotAvailable) => handle_clipboard_read(
				selection,
				paste::MimeType::Specific(GNOME_COPIED_FILES_MIME),
				read_file_list,
			),
			Err(error) => Err(error),
		}
	}

	pub(crate) fn set_file_list(
		&self,
		file_list: &[impl AsRef<Path>],
		selection: LinuxClipboardKind,
		wait: WaitConfig,
		exclude_from_history: bool,
	) -> Result<(), Error> {
		let opts = options(wait, selection)?;
		let files = paths_to_uri_list(file_list)?;
		let gnome_files = gnome_copied_files_from_uri_list(&files);

		let mut sources = Vec::with_capacity(if exclude_from_history { 3 } else { 2 });
		sources.push(MimeSource {
			source: Source::Bytes(files.into_bytes().into_boxed_slice()),
			mime_type: MimeType::Specific(String::from(URI_LIST_MIME)),
		});
		sources.push(MimeSource {
			source: Source::Bytes(gnome_files.into_boxed_slice()),
			mime_type: MimeType::Specific(String::from(GNOME_COPIED_FILES_MIME)),
		});

		add_clipboard_exclusions(exclude_from_history, &mut sources);

		opts.copy_multi(sources).map_err(handle_copy_error)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::{io::Write, os::unix::net::UnixStream, thread};

	#[test]
	fn test_read_keeps_waiting_for_a_slow_owner() {
		let timeout = Duration::from_secs(2);
		let (reader, mut owner) = UnixStream::pair().unwrap();

		let owner = thread::spawn(move || {
			// Takes longer than the timeout in total, but is never silent for that long.
			for chunk in ["one, ", "two, ", "three"] {
				thread::sleep(timeout / 2);
				owner.write_all(chunk.as_bytes()).unwrap();
			}
		});

		assert_eq!(read_to_end(reader, timeout).unwrap(), b"one, two, three");
		owner.join().unwrap();
	}

	#[test]
	fn test_read_gives_up_on_a_silent_owner() {
		let (reader, mut owner) = UnixStream::pair().unwrap();
		owner.write_all(b"one, ").unwrap();

		// `owner` stays open, as it does in a process that hangs.
		let result = read_to_end(reader, Duration::from_millis(100));
		assert!(matches!(result, Err(Error::Unknown { .. })), "{result:?}");
	}
}
