//! How deep JSON nests, checked before anything parses it, so that the
//! decoder's recursion, and so its stack, is bounded by a depth of ours
//! rather than by the input (or by serde_json's own limit of 128).

use crate::{intent::MAX_INTENT_DEPTH, JsonError, MAX_JSON_DEPTH};

/// Refuse `json` as `json.depth` when its arrays and objects nest deeper
/// than [`MAX_JSON_DEPTH`], the most a valid `manyui-document/1` document
/// does. [`crate::decode`] runs it first; a firmware can run it on its own
/// buffer before handing it to any parser. [`check_depth_within`] with
/// that depth.
pub fn check_depth(json: &[u8]) -> Result<(), JsonError> {
    check_depth_within(json, MAX_JSON_DEPTH)
}

/// Refuse a `manyui-intent/1` event as `json.depth` when its arrays and
/// objects nest deeper than [`MAX_INTENT_DEPTH`], as [`check_depth`] does
/// for a document. [`crate::decode_event`] runs it first.
/// [`check_depth_within`] with that depth.
pub fn check_intent_depth(json: &[u8]) -> Result<(), JsonError> {
    check_depth_within(json, MAX_INTENT_DEPTH)
}

/// Refuse `json` as `json.depth` when its arrays and objects nest deeper
/// than `max`, a depth the caller chooses: a firmware that sized its
/// decoding stack for the documents it shows, say 40 levels, refuses
/// deeper ones by name before any parser reads them, valid or not. Each
/// `{` and `[` counts one level, as for [`MAX_JSON_DEPTH`].
///
/// `max` is not clamped: the scan does what it says for any depth, and
/// serves events ([`MAX_INTENT_DEPTH`]) as well as documents. A `max`
/// above [`MAX_JSON_DEPTH`] gives a document nothing more, since
/// [`crate::decode`] still refuses it beyond that depth, and a `max` of 0
/// refuses every array and object.
///
/// A scan of the bytes with a counter, without recursion or allocation,
/// stopping at the first `[` or `{` one level too deep, whose line and
/// column, from 1, the column in bytes, the error gives. Brackets and
/// braces inside strings are not counted, an escaped quote (`\"`) does not
/// end a string, and an escaped backslash (`\\`) escapes nothing after
/// it. Nothing else is checked: malformed JSON within the depth passes,
/// for the parser to refuse it. Since a parser reads valid JSON's strings
/// as the scan does, and stops at the first error, it never nests deeper
/// than the scan counted.
pub fn check_depth_within(json: &[u8], max: usize) -> Result<(), JsonError> {
    let mut depth = 0usize;
    let (mut in_string, mut escaped) = (false, false);
    // Lines as serde_json counts them: every line feed, in a string too.
    let (mut line, mut line_start) = (1usize, 0usize);
    for (index, &byte) in json.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b'[' | b'{' => {
                    depth += 1;
                    if depth > max {
                        return Err(JsonError {
                            position: Some((line, index - line_start + 1)),
                            ..JsonError::new("json.depth")
                        });
                    }
                }
                // A closer too many is the parser's to refuse.
                b']' | b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if byte == b'\n' {
            line += 1;
            line_start = index + 1;
        }
    }
    Ok(())
}
