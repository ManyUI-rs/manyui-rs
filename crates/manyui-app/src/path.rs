//! Paths an engine asks for, and the URLs a host builds from them (MUI-039).

use std::fmt;

/// The longest path an engine may ask for, in bytes.
pub const PATH_BYTES: usize = 4096;

/// Why a path, a query or an API base was refused. Names no content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    /// Empty, longer than 4096 bytes (`PATH_BYTES`), or not starting with one `/`.
    Shape,
    /// A scheme or an authority (`//`): a path is always relative to the
    /// API base.
    NotRelative,
    /// A control character, a space, a backslash, `;`, `?` or `#`. A `;`
    /// would start path parameters, which some servers strip before
    /// resolving dot segments (`..;x`).
    Character,
    /// A `.` or `..` segment, plain or percent-encoded.
    DotSegment,
    /// An encoded slash or backslash (`%2f`, `%5c`), an encoded percent
    /// (`%25`, which a server decoding twice would read as an encoding),
    /// encoded text that is not UTF-8 or holds a control or bidirectional
    /// character (C1 included, `%C2%80`; an encoded space is allowed), or a `%` not followed by two
    /// hexadecimal digits.
    Encoding,
    /// The API base is not `https://`, or `http://` to a loopback address,
    /// or has user information, a query or a fragment.
    Base,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Shape => "path is empty, too long or not absolute",
            Self::NotRelative => "path names a scheme or an authority",
            Self::Character => "path holds a character it may not",
            Self::DotSegment => "path holds a dot segment",
            Self::Encoding => "path holds an encoding it may not",
            Self::Base => "API base is not https or loopback http",
        };
        f.write_str(text)
    }
}

impl std::error::Error for PathError {}

/// A path relative to the product's API base, such as `/api/v1/nodes`,
/// checked so that a host can never be led outside that base: no scheme or
/// authority, no dot segment even percent-encoded, no backslash, no encoded
/// slash, no control character. Segments are kept as the engine encoded
/// them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ApiPath(String);

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A segment with its percent-encoding undone, refusing encodings that could
/// change how a server splits or normalises the path.
fn decoded(segment: &str) -> Result<Vec<u8>, PathError> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(PathError::Encoding);
            };
            let value = high * 16 + low;
            if matches!(value, b'/' | b'\\' | b'%') {
                return Err(PathError::Encoding);
            }
            out.push(value);
            index += 3;
        } else {
            out.push(byte);
            index += 1;
        }
    }
    // Checked as characters, so that a control encoded in UTF-8 (C1) is
    // refused like a single-byte one.
    let text = std::str::from_utf8(&out).map_err(|_| PathError::Encoding)?;
    if text
        .chars()
        .any(|c| c.is_control() || manyui_core::is_bidi_control(c))
    {
        return Err(PathError::Encoding);
    }
    Ok(out)
}

impl ApiPath {
    /// Check `path`.
    ///
    /// # Errors
    ///
    /// See [`PathError`].
    pub fn new(path: &str) -> Result<Self, PathError> {
        if path.is_empty() || path.len() > PATH_BYTES || !path.starts_with('/') {
            return Err(PathError::Shape);
        }
        if path.starts_with("//") {
            return Err(PathError::NotRelative);
        }
        if path
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | ';' | '?' | '#'))
        {
            return Err(PathError::Character);
        }
        for segment in path.split('/').skip(1) {
            let segment = decoded(segment)?;
            if segment == b"." || segment == b".." {
                return Err(PathError::DotSegment);
            }
        }
        Ok(Self(path.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn loopback(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if host == "localhost" || host == "[::1]" {
        return true;
    }
    let mut parts = host.split('.');
    parts.next() == Some("127")
        && parts.clone().count() == 3
        && parts.all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// Percent-encode a query name or value: everything but unreserved
/// characters (RFC 3986).
fn encode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(b"0123456789ABCDEF"[usize::from(byte >> 4)]));
            out.push(char::from(b"0123456789ABCDEF"[usize::from(byte & 15)]));
        }
    }
}

/// The URL a host requests: `base` (the product's API base, such as
/// `https://cluster.example.org` or `https://host/agentconsole`), then
/// `path`, then the query encoded. A browser host does the same with its
/// own URL parser and checks that the result keeps the base's origin and
/// path prefix.
///
/// # Errors
///
/// [`PathError::Base`] unless `base` is `https://`, or `http://` to a
/// loopback address (`localhost`, `127.0.0.0/8`, `[::1]`), without user
/// information, query or fragment; [`PathError::Character`] for a control
/// character in the query. `localhost.`, with a trailing dot, is not taken
/// for loopback. The base is the host's configuration: its own path prefix
/// is kept as given, not checked for dot segments.
pub fn resolve(
    base: &str,
    path: &ApiPath,
    query: &[(String, String)],
) -> Result<String, PathError> {
    let (secure, rest) = if let Some(rest) = base.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = base.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(PathError::Base);
    };
    let (authority, prefix) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
    if authority.is_empty()
        || authority.contains('@')
        || base.contains(['?', '#', '\\'])
        || base.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(PathError::Base);
    }
    let host = match authority.rfind(':') {
        Some(colon) if !authority.ends_with(']') => authority.get(..colon).unwrap_or(""),
        _ => authority,
    };
    if !secure && !loopback(host) {
        return Err(PathError::Base);
    }
    let prefix = prefix.trim_end_matches('/');
    let mut url = String::with_capacity(base.len() + path.0.len() + 1);
    url.push_str(if secure { "https://" } else { "http://" });
    url.push_str(authority);
    if !prefix.is_empty() {
        url.push('/');
        url.push_str(prefix);
    }
    url.push_str(&path.0);
    for (index, (name, value)) in query.iter().enumerate() {
        if name.chars().chain(value.chars()).any(char::is_control) {
            return Err(PathError::Character);
        }
        url.push(if index == 0 { '?' } else { '&' });
        encode(name, &mut url);
        url.push('=');
        encode(value, &mut url);
    }
    Ok(url)
}
