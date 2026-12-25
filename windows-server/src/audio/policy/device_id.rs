//! The routing API does not accept plain MMDevice IDs such as
//! `{0.0.0.00000000}.{guid}`. It wants the device-interface path that wraps them.

const PREFIX: &str = r"\\?\SWD#MMDEVAPI#";
const RENDER_SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
const CAPTURE_SUFFIX: &str = "#{2eef81be-33fa-4800-9670-1cd474972c3f}";

use crate::model::Flow;

/// Turns a plain MMDevice ID into the form the routing API expects.
pub fn wrap(device_id: &str, flow: Flow) -> String {
    let suffix = match flow {
        Flow::Output => RENDER_SUFFIX,
        Flow::Input => CAPTURE_SUFFIX,
    };
    format!("{PREFIX}{device_id}{suffix}")
}

/// Reverses [`wrap`]. Text that is not wrapped comes back unchanged.
/// Windows is not consistent about letter case here, so matching ignores it.
pub fn unwrap(wrapped: &str) -> &str {
    let mut id = wrapped;
    if let Some(head) = id.get(..PREFIX.len())
        && head.eq_ignore_ascii_case(PREFIX)
    {
        id = &id[PREFIX.len()..];
    }
    for suffix in [RENDER_SUFFIX, CAPTURE_SUFFIX] {
        if let Some(cut) = id.len().checked_sub(suffix.len())
            && let Some(tail) = id.get(cut..)
            && tail.eq_ignore_ascii_case(suffix)
        {
            return &id[..cut];
        }
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "{0.0.0.00000000}.{b3f8fa53-0004-438e-9003-51a46e139bfc}";

    #[test]
    fn wraps_output_devices() {
        assert_eq!(
            wrap(ID, Flow::Output),
            r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{b3f8fa53-0004-438e-9003-51a46e139bfc}#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
        );
    }

    #[test]
    fn unwrap_reverses_wrap_for_both_flows() {
        assert_eq!(unwrap(&wrap(ID, Flow::Output)), ID);
        assert_eq!(unwrap(&wrap(ID, Flow::Input)), ID);
    }

    #[test]
    fn unwrap_ignores_case() {
        assert_eq!(unwrap(&wrap(ID, Flow::Output).to_uppercase()), ID.to_uppercase());
    }

    #[test]
    fn unwrap_leaves_other_text_alone() {
        for text in ["", "abc", ID, "日本語のデバイス"] {
            assert_eq!(unwrap(text), text);
        }
    }
}
