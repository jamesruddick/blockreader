//! Recognizes signed and armored text, and checks Bitcoin message signatures.

use std::str::FromStr;
use std::sync::LazyLock;

use bitcoin::Address;
use bitcoin::secp256k1::{Secp256k1, VerifyOnly};
use bitcoin::sign_message::{MessageSignature, signed_msg_hash};

use crate::decode;
use crate::finding::Reason;

const BEGIN: &str = "-----BEGIN BITCOIN SIGNED MESSAGE-----";
const SIGNATURE: [&str; 2] = ["-----BEGIN SIGNATURE-----", "-----BEGIN BITCOIN SIGNATURE-----"];
const PGP: &str = "-----BEGIN PGP ";

static SECP: LazyLock<Secp256k1<VerifyOnly>> = LazyLock::new(Secp256k1::verification_only);

/// Why armored text stands out, if it is armored.
pub fn armor(text: &str) -> Option<Reason> {
    if text.contains(BEGIN) {
        return Some(if verify(text) { Reason::Signed } else { Reason::SignedUnchecked });
    }
    text.contains(PGP).then_some(Reason::Pgp)
}

/// Whether a Bitcoin signed message's signature matches its address.
fn verify(text: &str) -> bool {
    let text = text.replace("\r\n", "\n");
    let Some(start) = text.find(BEGIN).map(|at| at + BEGIN.len()) else { return false };
    let Some((marker, at)) =
        SIGNATURE.iter().filter_map(|m| Some((*m, text[start..].find(m)? + start))).min_by_key(|(_, at)| *at)
    else {
        return false;
    };
    let message = text[start..at].strip_prefix('\n').unwrap_or(&text[start..at]);
    let tail = &text[at + marker.len()..];
    let words = tail.split_whitespace().take(16);
    let mut address = None;
    let mut signature = None;
    for word in words {
        if address.is_none()
            && let Ok(found) = Address::from_str(word)
        {
            address = Some(found.assume_checked());
        } else if signature.is_none() {
            let bytes = decode::base64(word.as_bytes());
            signature = MessageSignature::from_slice(&bytes).ok();
        }
    }
    let (Some(address), Some(signature)) = (address, signature) else { return false };
    // Signers differ on whether the line break before the signature belongs to the message.
    [message.strip_suffix('\n').unwrap_or(message), message]
        .iter()
        .any(|candidate| signature.is_signed_by_address(&SECP, &address, signed_msg_hash(candidate)).unwrap_or(false))
}
