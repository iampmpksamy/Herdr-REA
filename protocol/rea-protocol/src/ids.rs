//! Identities and their exact formats (contract data_model "IDENTITIES AND NAMESPACING"),
//! plus the byte encodings the wire uses: base64url without padding (`b64u`) and lowercase hex.
//!
//! Every validator is exact: it accepts only the canonical spelling, so a value that passes can be
//! used as a map key (deduplication, lease keys) without normalizing.

use sha2::{Digest, Sha256};

/// Crockford base32, lowercase: the alphabet of every 26-character id.
pub const CROCKFORD: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
/// Crockford base32, uppercase: the alphabet of the pairing code.
pub const CROCKFORD_UPPER: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Characters after the prefix of an id: 26 Crockford symbols carry 128 random bits.
pub const ID_BODY_LEN: usize = 26;
/// herdr-core terminal address symbols (core terminals.rs SYMBOLS, base 30).
pub const ADDRESS_SYMBOLS: &[u8; 30] = b"0123456789bcdfghjkmnpqrstvwxyz";

/// The Hub-issued id kinds, each `<prefix>` + 26 Crockford characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IdKind {
    Hub,
    Device,
    Machine,
    PairingWindow,
    PairingRequest,
    Sighting,
    ConnectorSession,
    Client,
    Op,
}

impl IdKind {
    pub const ALL: [IdKind; 9] = [
        IdKind::Hub,
        IdKind::Device,
        IdKind::Machine,
        IdKind::PairingWindow,
        IdKind::PairingRequest,
        IdKind::Sighting,
        IdKind::ConnectorSession,
        IdKind::Client,
        IdKind::Op,
    ];

    pub const fn prefix(self) -> &'static str {
        match self {
            IdKind::Hub => "hb_",
            IdKind::Device => "dv_",
            IdKind::Machine => "mc_",
            IdKind::PairingWindow => "pw_",
            IdKind::PairingRequest => "pr_",
            IdKind::Sighting => "sg_",
            IdKind::ConnectorSession => "cs_",
            IdKind::Client => "cl_",
            IdKind::Op => "op_",
        }
    }

    /// The kind of a well-formed id.
    pub fn of(id: &str) -> Option<IdKind> {
        IdKind::ALL.into_iter().find(|k| is_id(*k, id))
    }
}

fn is_crockford(b: u8) -> bool {
    CROCKFORD.contains(&b)
}

/// `^<prefix>[0-9a-hjkmnp-tv-z]{26}$`
pub fn is_id(kind: IdKind, s: &str) -> bool {
    s.strip_prefix(kind.prefix()).is_some_and(|b| b.len() == ID_BODY_LEN && b.bytes().all(is_crockford))
}

/// Encodes 128 random bits as an id of `kind` (big-endian, two leading zero bits).
pub fn encode_id(kind: IdKind, random: [u8; 16]) -> String {
    let mut n = u128::from_be_bytes(random);
    let mut body = [0u8; ID_BODY_LEN];
    for slot in body.iter_mut().rev() {
        *slot = CROCKFORD[(n & 31) as usize];
        n >>= 5;
    }
    let mut out = String::with_capacity(3 + ID_BODY_LEN);
    out.push_str(kind.prefix());
    out.extend(body.iter().map(|&b| b as char));
    out
}

/// A fresh random id (feature `crypto`, which brings the OS random generator).
#[cfg(feature = "crypto")]
pub fn new_id(kind: IdKind) -> String {
    let mut r = [0u8; 16];
    rand::fill(&mut r[..]);
    encode_id(kind, r)
}

/// A UUID v4 or v7 in canonical lowercase form (8-4-4-4-12, RFC 9562 variant).
pub fn is_uuid_v4_or_v7(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, &c) in b.iter().enumerate() {
        let ok = match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(&c),
        };
        if !ok {
            return false;
        }
    }
    matches!(b[14], b'4' | b'7') && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}

/// A client-generated op id: `op_` + 26 Crockford, or a lowercase UUID v4/v7. Uppercase spellings
/// are refused so one operation can never be deduplicated under two keys.
pub fn is_op_id(s: &str) -> bool {
    is_id(IdKind::Op, s) || is_uuid_v4_or_v7(s)
}

/// herdr-core CoreInfo.id: `^[0-9a-f]{32}$`.
pub fn is_core_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// A canonical local terminal address: `^t[1-9][0-9bcdfghjkmnpqrstvwxyz]{0,6}$`.
/// Names, `machine/tN` and anything else are refused.
pub fn is_terminal_address(s: &str) -> bool {
    let b = s.as_bytes();
    (2..=8).contains(&b.len()) && b[0] == b't' && (b'1'..=b'9').contains(&b[1]) && b[2..].iter().all(|c| ADDRESS_SYMBOLS.contains(c))
}

/// Core name rules for document names (contract): starts with a letter, 32 characters or fewer,
/// `[a-z0-9._-]` after that, and not id-shaped (neither a terminal address nor a core id).
pub fn is_doc_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty() && b.len() <= 32 && b[0].is_ascii_lowercase() && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')) && !is_terminal_address(s) && !is_core_id(s)
}

/// A machine alias on a core (`machine.add` name; core addr.rs: starts with a-z or 0-9,
/// not id-shaped). Used for Hub-SSH addresses `<alias>/<tN>`.
pub fn is_machine_alias(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-'))
        && !is_terminal_address(s)
        && !is_core_id(s)
}

/// A globally unique terminal reference `<core_id>/<address>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TerminalRef {
    pub core_id: String,
    pub address: String,
}

impl TerminalRef {
    pub fn parse(s: &str) -> Option<TerminalRef> {
        let (core, addr) = s.split_once('/')?;
        (is_core_id(core) && is_terminal_address(addr)).then(|| TerminalRef { core_id: core.to_owned(), address: addr.to_owned() })
    }
}

impl std::fmt::Display for TerminalRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.core_id, self.address)
    }
}

/// A Hub-SSH address on the Hub core: `<alias>/<tN>`, exactly one hop. Deeper paths are refused.
pub fn parse_hub_ssh_address(s: &str) -> Option<(&str, &str)> {
    let (alias, addr) = s.split_once('/')?;
    (is_machine_alias(alias) && is_terminal_address(addr)).then_some((alias, addr))
}

/// What a client may create in a `herdr-app` document (the desktop's fresh_id prefixes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceIdKind {
    Space,
    Tab,
    Pane,
    Container,
}

impl WorkspaceIdKind {
    pub const fn prefix(self) -> &'static str {
        match self {
            WorkspaceIdKind::Space => "sp",
            WorkspaceIdKind::Tab => "tb",
            WorkspaceIdKind::Pane => "p",
            WorkspaceIdKind::Container => "s",
        }
    }
}

/// A client-created workspace id: `^(sp|tb|p|s)[0-9a-f]{32}$` with the prefix of `kind`.
pub fn is_new_workspace_id(kind: WorkspaceIdKind, s: &str) -> bool {
    s.strip_prefix(kind.prefix()).is_some_and(|h| h.len() == 32 && h.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
}

/// The desktop's fresh_id format from 16 random bytes: prefix + two 64-bit lowercase hex halves.
pub fn workspace_id_from_bytes(kind: WorkspaceIdKind, random: [u8; 16]) -> String {
    format!("{}{}", kind.prefix(), hex_encode(&random))
}

/// A fresh workspace id (feature `crypto`).
#[cfg(feature = "crypto")]
pub fn new_workspace_id(kind: WorkspaceIdKind) -> String {
    let mut r = [0u8; 16];
    rand::fill(&mut r[..]);
    workspace_id_from_bytes(kind, r)
}

/// Ids read from a document that the web may display and edit: `^[A-Za-z0-9_.:-]{1,80}$`.
pub fn is_doc_id(s: &str) -> bool {
    (1..=80).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b':' | b'-'))
}

/// A space reference `<machine_id>:<space_id>` (favorites, deep links).
pub fn parse_space_ref(s: &str) -> Option<(&str, &str)> {
    let (machine, space) = s.split_once(':')?;
    (is_id(IdKind::Machine, machine) && is_doc_id(space)).then_some((machine, space))
}

/// The 8-hex session tag a lease records: the first 8 hex characters of SHA-256(Hub session id).
pub fn session_tag(hub_session_id: &str) -> String {
    hex_encode(&sha256(hub_session_id.as_bytes())[..4])
}

/// `^[0-9a-f]{8}$`
pub fn is_session_tag(s: &str) -> bool {
    s.len() == 8 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(data);
    let mut out = [0u8; 32];
    out.copy_from_slice(digest.as_slice());
    out
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_encode(&sha256(data))
}

/// fpr(k): the first 8 bytes of SHA-256(k) as 4 uppercase hex groups, e.g. `7F3A-91C2-0BD4-55E1`.
pub fn fingerprint(key: &[u8]) -> String {
    let d = sha256(key);
    let h: Vec<String> = d[..8].chunks(2).map(|c| format!("{:02X}{:02X}", c[0], c[1])).collect();
    h.join("-")
}

/// `^[0-9A-F]{4}(-[0-9A-F]{4}){3}$`
pub fn is_fingerprint(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 19 && b.iter().enumerate().all(|(i, &c)| if i % 5 == 4 { c == b'-' } else { c.is_ascii_digit() || (b'A'..=b'F').contains(&c) })
}

/// The pairing code without dashes: 10 uppercase Crockford characters (50 bits).
pub const PAIRING_CODE_LEN: usize = 10;

/// Normalizes a typed pairing code: upper-cased, '-' and spaces removed, I and L read as 1, O as 0.
/// Returns None unless exactly 10 Crockford characters remain.
pub fn normalize_pairing_code(code: &str) -> Option<String> {
    let mut out = String::with_capacity(PAIRING_CODE_LEN);
    for c in code.chars() {
        let c = match c.to_ascii_uppercase() {
            '-' | ' ' => continue,
            'I' | 'L' => '1',
            'O' => '0',
            c => c,
        };
        if !c.is_ascii() || !CROCKFORD_UPPER.contains(&(c as u8)) {
            return None;
        }
        out.push(c);
    }
    (out.len() == PAIRING_CODE_LEN).then_some(out)
}

/// What the Hub stores for a window: hex(SHA-256(normalized code)).
pub fn pairing_code_hash(normalized: &str) -> String {
    sha256_hex(normalized.as_bytes())
}

/// 50 random bits as a displayable code `XXXXX-XXXXX`.
pub fn pairing_code_from_bits(bits: u64) -> String {
    let mut n = bits & ((1u64 << 50) - 1);
    let mut chars = [0u8; PAIRING_CODE_LEN];
    for slot in chars.iter_mut().rev() {
        *slot = CROCKFORD_UPPER[(n & 31) as usize];
        n >>= 5;
    }
    let s: String = chars.iter().map(|&b| b as char).collect();
    format!("{}-{}", &s[..5], &s[5..])
}

/// A fresh pairing code (feature `crypto`).
#[cfg(feature = "crypto")]
pub fn new_pairing_code() -> String {
    let mut r = [0u8; 8];
    rand::fill(&mut r[..]);
    pairing_code_from_bits(u64::from_le_bytes(r))
}

const B64U: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url without padding (RFC 4648 §5).
pub fn b64u_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        let take = chunk.len() + 1;
        for i in 0..take {
            out.push(B64U[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// Strict base64url decoding: no padding, no whitespace, and the unused trailing bits must be
/// zero, so every byte string has exactly one accepted spelling.
pub fn b64u_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() % 4 == 1 {
        return None;
    }
    let val = |c: u8| -> Option<u32> { B64U.iter().position(|&x| x == c).map(|p| p as u32) };
    let mut out = Vec::with_capacity(b.len() * 3 / 4);
    for chunk in b.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c)? << (18 - 6 * i);
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        let keep = chunk.len() - 1;
        // Bits past the last whole byte must be zero (canonical form).
        let mask = match keep {
            1 => 0x00ffff,
            2 => 0x0000ff,
            _ => 0,
        };
        if n & mask != 0 {
            return None;
        }
        out.extend_from_slice(&bytes[..keep]);
    }
    Some(out)
}

/// b64u decoding that also requires an exact byte length.
pub fn b64u_decode_len<const N: usize>(s: &str) -> Option<[u8; N]> {
    b64u_decode(s)?.try_into().ok()
}

pub fn hex_encode(data: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(data.len() * 2);
    for &b in data {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

/// Lowercase hex only.
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    let v = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    b.chunks(2).map(|p| Some(v(p[0])? << 4 | v(p[1])?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_have_a_prefix_and_26_crockford_characters() {
        let id = encode_id(IdKind::Device, [0xff; 16]);
        assert_eq!(id, "dv_7zzzzzzzzzzzzzzzzzzzzzzzzz");
        assert!(is_id(IdKind::Device, &id));
        assert_eq!(encode_id(IdKind::Op, [0; 16]), "op_00000000000000000000000000");
        assert_eq!(IdKind::of(&id), Some(IdKind::Device));
        for bad in ["dv_7zzzzzzzzzzzzzzzzzzzzzzzz", "dv_7zzzzzzzzzzzzzzzzzzzzzzzzzz", "dv_7zzzzzzzzzzzzzzzzzzzzzzzzi", "dv_7zzzzzzzzzzzzzzzzzzzzzzzzU", "mc_7zzzzzzzzzzzzzzzzzzzzzzzzz "] {
            assert!(!is_id(IdKind::Device, bad), "{bad}");
        }
        assert!(!is_id(IdKind::Machine, &id));
        for k in IdKind::ALL {
            assert!(is_id(k, &encode_id(k, *b"0123456789abcdef")));
        }
    }

    #[test]
    fn op_ids_accept_crockford_or_lowercase_uuid_v4_v7_only() {
        assert!(is_op_id("op_01h2xcejqtf2nbrexx3vqjhp41"));
        assert!(is_op_id("3f2504e0-4f89-41d3-9a0c-0305e82c3301"));
        assert!(is_op_id("01890a5d-ac96-774b-bcce-b302099a8057"));
        assert!(!is_op_id("3F2504E0-4F89-41D3-9A0C-0305E82C3301"), "uppercase would dedupe under a second key");
        assert!(!is_op_id("3f2504e0-4f89-11d3-9a0c-0305e82c3301"), "v1");
        assert!(!is_op_id("3f2504e0-4f89-41d3-7a0c-0305e82c3301"), "variant");
        assert!(!is_op_id("op_01h2xcejqtf2nbrexx3vqjhp4"));
    }

    #[test]
    fn terminal_addresses_are_canonical_tn_only() {
        for ok in ["t1", "t9", "t1b", "t10", "t1zzzzzz", "t9000000"] {
            assert!(is_terminal_address(ok), "{ok}");
        }
        for bad in ["", "t", "t0", "t01", "ta", "tb", "T1", "t1a", "t1e", "t1i", "t1o", "t1u", "t1l", "t1zzzzzzz", "x/t3", "t3/", "main", " t1", "t1\n"] {
            assert!(!is_terminal_address(bad), "{bad:?}");
        }
    }

    #[test]
    fn core_ids_refs_and_hub_ssh_addresses() {
        let core = "0123456789abcdef0123456789abcdef";
        assert!(is_core_id(core));
        assert!(!is_core_id(&core.to_uppercase()));
        assert!(!is_core_id(&core[1..]));
        let r = TerminalRef::parse(&format!("{core}/t3")).unwrap();
        assert_eq!(r.to_string(), format!("{core}/t3"));
        assert!(TerminalRef::parse(&format!("{core}/x/t3")).is_none());
        assert!(TerminalRef::parse(&format!("{core}/main")).is_none());
        assert_eq!(parse_hub_ssh_address("nas/t7"), Some(("nas", "t7")));
        assert!(parse_hub_ssh_address("nas/x/t7").is_none(), "one hop only");
        assert!(parse_hub_ssh_address("t1/t7").is_none(), "an id-shaped alias");
        assert!(parse_hub_ssh_address("Nas/t7").is_none());
    }

    #[test]
    fn doc_names_follow_core_name_rules() {
        assert!(is_doc_name("herdr-app"));
        assert!(is_doc_name("rea.control"));
        for bad in ["", "1abc", "t7", "Rea.control", "-x", "a b", "rea/control", &"a".repeat(33)] {
            assert!(!is_doc_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn workspace_ids() {
        let sp = workspace_id_from_bytes(WorkspaceIdKind::Space, [0xab; 16]);
        assert_eq!(sp, format!("sp{}", "ab".repeat(16)));
        assert!(is_new_workspace_id(WorkspaceIdKind::Space, &sp));
        assert!(!is_new_workspace_id(WorkspaceIdKind::Tab, &sp));
        assert!(!is_new_workspace_id(WorkspaceIdKind::Container, &sp), "s + p... is not 32 hex");
        assert!(is_new_workspace_id(WorkspaceIdKind::Pane, &format!("p{}", "0".repeat(32))));
        assert!(!is_new_workspace_id(WorkspaceIdKind::Pane, &format!("p{}", "A".repeat(32))));
        assert!(is_doc_id("sp0123") && is_doc_id("legacy:id.1-x_y") && is_doc_id(&"a".repeat(80)));
        for bad in ["", "a/b", "a b", "é", "<x>", &"a".repeat(81)] {
            assert!(!is_doc_id(bad), "{bad:?}");
        }
        let m = encode_id(IdKind::Machine, [1; 16]);
        assert_eq!(parse_space_ref(&format!("{m}:sp1")), Some((m.as_str(), "sp1")));
        assert!(parse_space_ref("dv_x:sp1").is_none());
    }

    #[test]
    fn fingerprints_session_tags_and_sha256() {
        // SHA-256("abc") = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(fingerprint(b"abc"), "BA78-16BF-8F01-CFEA");
        assert!(is_fingerprint("BA78-16BF-8F01-CFEA"));
        assert!(!is_fingerprint("ba78-16bf-8f01-cfea"));
        assert_eq!(session_tag("abc"), "ba7816bf");
        assert!(is_session_tag("ba7816bf") && !is_session_tag("BA7816BF"));
    }

    #[test]
    fn pairing_codes_normalize_and_hash() {
        assert_eq!(normalize_pairing_code("k7qp2-m9xrd").as_deref(), Some("K7QP2M9XRD"));
        assert_eq!(normalize_pairing_code("K7QP2 M9XRD").as_deref(), Some("K7QP2M9XRD"));
        assert_eq!(normalize_pairing_code("IL0O0-00000").as_deref(), Some("1100000000"));
        assert!(normalize_pairing_code("K7QP2-M9XR").is_none());
        assert!(normalize_pairing_code("K7QP2-M9XRU").is_none(), "U is not Crockford");
        assert!(normalize_pairing_code("K7QP2-M9XRÐ").is_none());
        assert_eq!(pairing_code_hash("K7QP2M9XRD"), sha256_hex(b"K7QP2M9XRD"));
        let c = pairing_code_from_bits(u64::MAX);
        assert_eq!(c, "ZZZZZ-ZZZZZ");
        assert_eq!(pairing_code_from_bits(0), "00000-00000");
        assert_eq!(normalize_pairing_code(&c).as_deref(), Some("ZZZZZZZZZZ"));
    }

    #[test]
    fn b64u_matches_rfc4648_and_is_strict() {
        for (raw, enc) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(b64u_encode(raw.as_bytes()), enc);
            assert_eq!(b64u_decode(enc).unwrap(), raw.as_bytes());
        }
        assert_eq!(b64u_encode(&[0xfb, 0xff]), "-_8");
        assert_eq!(b64u_decode("-_8").unwrap(), vec![0xfb, 0xff]);
        for bad in ["Zg==", "Z", "Zh", "Zm9v Yg", "+/8", "Zm9vYmF="] {
            assert!(b64u_decode(bad).is_none(), "{bad}");
        }
        assert!(b64u_decode("Zh").is_none(), "non-zero trailing bits");
        assert!(b64u_decode("Zm9").is_none(), "\"fo\" is Zm8; Zm9 carries a non-zero unused bit");
        assert!(b64u_decode_len::<32>(&b64u_encode(&[7; 32])).is_some());
        assert!(b64u_decode_len::<32>(&b64u_encode(&[7; 31])).is_none());
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(b64u_decode(&b64u_encode(&all)).unwrap(), all);
    }

    #[test]
    fn hex_is_lowercase_and_strict() {
        assert_eq!(hex_encode(&[0, 0xab, 0xff]), "00abff");
        assert_eq!(hex_decode("00abff").unwrap(), vec![0, 0xab, 0xff]);
        assert!(hex_decode("00ABFF").is_none());
        assert!(hex_decode("0").is_none());
    }
}
