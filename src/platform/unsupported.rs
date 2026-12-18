/*
SPDX-License-Identifier: Apache-2.0 OR MIT

Copyright 2022 The Arboard contributors

The project to which this file belongs is licensed under either of
the Apache 2.0 or the MIT license at the licensee's choice. The terms
and conditions of the chosen license apply to this file.
*/

//! Placeholder backend for Apple platforms other than macOS (iOS, tvOS,
//! watchOS and visionOS), which have no clipboard implementation yet.
//! It lets the crate compile on those targets instead of pulling in the
//! Linux X11/Wayland backend; every operation reports that the clipboard
//! is not supported.

use std::{
	borrow::Cow,
	marker::PhantomData,
	path::{Path, PathBuf},
};

use crate::common::Error;
#[cfg(feature = "image-data")]
use crate::common::ImageData;

pub(crate) struct Clipboard;

impl Clipboard {
	pub(crate) fn new() -> Result<Self, Error> {
		Err(Error::ClipboardNotSupported)
	}
}

pub(crate) struct Get<'clipboard> {
	_clipboard: PhantomData<&'clipboard mut Clipboard>,
}

impl<'clipboard> Get<'clipboard> {
	pub(crate) fn new(_clipboard: &'clipboard mut Clipboard) -> Self {
		Get { _clipboard: PhantomData }
	}

	pub(crate) fn text(self) -> Result<String, Error> {
		Err(Error::ClipboardNotSupported)
	}

	pub(crate) fn html(self) -> Result<String, Error> {
		Err(Error::ClipboardNotSupported)
	}

	#[cfg(feature = "image-data")]
	pub(crate) fn image(self) -> Result<ImageData<'static>, Error> {
		Err(Error::ClipboardNotSupported)
	}

	pub(crate) fn file_list(self) -> Result<Vec<PathBuf>, Error> {
		Err(Error::ClipboardNotSupported)
	}
}

pub(crate) struct Set<'clipboard> {
	_clipboard: PhantomData<&'clipboard mut Clipboard>,
}

impl<'clipboard> Set<'clipboard> {
	pub(crate) fn new(_clipboard: &'clipboard mut Clipboard) -> Self {
		Set { _clipboard: PhantomData }
	}

	pub(crate) fn text(self, _data: Cow<'_, str>) -> Result<(), Error> {
		Err(Error::ClipboardNotSupported)
	}

	pub(crate) fn html(
		self,
		_data: Cow<'_, str>,
		_alt_text: Option<Cow<'_, str>>,
	) -> Result<(), Error> {
		Err(Error::ClipboardNotSupported)
	}

	#[cfg(feature = "image-data")]
	pub(crate) fn image(self, _data: ImageData<'_>) -> Result<(), Error> {
		Err(Error::ClipboardNotSupported)
	}

	pub(crate) fn file_list(self, _file_list: &[impl AsRef<Path>]) -> Result<(), Error> {
		Err(Error::ClipboardNotSupported)
	}
}

pub(crate) struct Clear<'clipboard> {
	_clipboard: PhantomData<&'clipboard mut Clipboard>,
}

impl<'clipboard> Clear<'clipboard> {
	pub(crate) fn new(_clipboard: &'clipboard mut Clipboard) -> Self {
		Clear { _clipboard: PhantomData }
	}

	pub(crate) fn clear(self) -> Result<(), Error> {
		Err(Error::ClipboardNotSupported)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn clipboard_is_not_supported() {
		assert!(matches!(Clipboard::new(), Err(Error::ClipboardNotSupported)));
	}
}
