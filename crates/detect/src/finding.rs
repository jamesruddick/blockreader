use serde::{Deserialize, Serialize};

use crate::source::Source;

macro_rules! codes {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $code:literal => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "lowercase")]
        #[repr(u8)]
        pub enum $name { $($variant = $code),+ }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            pub fn from_code(code: u8) -> Option<Self> {
                match code { $($code => Some(Self::$variant),)+ _ => None }
            }

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

codes! {
    /// How sure we are that something was put there on purpose.
    Level { Clear = 0 => "clear", Possible = 1 => "possible", Repeated = 2 => "repeated", Raw = 3 => "raw" }
}

codes! {
    /// Which list a finding belongs to.
    View { Discoveries = 0 => "discoveries", Inscriptions = 1 => "inscriptions", Stamps = 2 => "stamps" }
}

codes! {
    Kind {
        Text = 0 => "text",
        Image = 1 => "image",
        Document = 2 => "document",
        Archive = 3 => "archive",
        Media = 4 => "media",
        Web = 5 => "web",
        Token = 6 => "token",
        Data = 7 => "data",
        Key = 8 => "key",
        Mnemonic = 9 => "mnemonic",
    }
}

codes! {
    Encoding { Plain = 0 => "plain", Gzip = 1 => "gzip", Brotli = 2 => "brotli" }
}

/// Why something was flagged. `count` on the finding fills in the number where there is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Reason {
    Words = 0,
    Script = 1,
    Art = 2,
    Sentence = 3,
    Address = 4,
    LongText = 5,
    Fragment = 6,
    PoolTag = 7,
    Marker = 8,
    Common = 9,
    FileProven = 10,
    FileUnproven = 11,
    FilePartial = 12,
    Checksum = 13,
    FakeKeys = 14,
    Inscription = 15,
    TokenRecord = 16,
    Delegate = 17,
    EmptyInscription = 18,
    Counterparty = 19,
    Stamp = 20,
    StampBroken = 21,
    ChecksumPartial = 22,
    Code = 23,
    PrivateKey = 24,
    Mnemonic = 25,
}

impl Reason {
    pub fn from_code(code: u8) -> Option<Self> {
        use Reason::*;
        [
            Words,
            Script,
            Art,
            Sentence,
            Address,
            LongText,
            Fragment,
            PoolTag,
            Marker,
            Common,
            FileProven,
            FileUnproven,
            FilePartial,
            Checksum,
            FakeKeys,
            Inscription,
            TokenRecord,
            Delegate,
            EmptyInscription,
            Counterparty,
            Stamp,
            StampBroken,
            ChecksumPartial,
            Code,
            PrivateKey,
            Mnemonic,
        ]
        .get(code as usize)
        .copied()
    }

    pub fn describe(self, count: u32) -> String {
        match self {
            Self::Words if count == 1 => "Contains a real word".into(),
            Self::Words => format!("Contains {count} real words"),
            Self::Script => format!("Contains {count} letters from one non-Latin alphabet"),
            Self::Art => "Looks like a drawing made of characters".into(),
            Self::Sentence => "Has the letters and spacing of a written sentence".into(),
            Self::Address => "Contains a web or email address".into(),
            Self::LongText => format!("{count} readable characters in a row, which chance does not produce"),
            Self::Fragment => "Short readable fragment".into(),
            Self::PoolTag => "Mining pool tag".into(),
            Self::Marker => "Marker used by a known protocol".into(),
            Self::Common => "The same text appears in 25 or more blocks".into(),
            Self::FileProven => "A complete file whose own structure checks out".into(),
            Self::FileUnproven => "Has a file's start and end, but the contents could not be confirmed".into(),
            Self::FilePartial => "Starts like a file, but the end is missing".into(),
            Self::Checksum => "The stored length and checksum match the data".into(),
            Self::FakeKeys => format!("{count} public keys that cannot be real keys, so they hold data"),
            Self::Inscription => "Stored as an Ordinals inscription".into(),
            Self::TokenRecord => "Routine token record".into(),
            Self::Delegate => "An inscription that shows another inscription's content".into(),
            Self::EmptyInscription => "An inscription with no content or an unknown type".into(),
            Self::Counterparty => "Counterparty record, unscrambled with its public key".into(),
            Self::Stamp => "Bitcoin Stamp".into(),
            Self::StampBroken => "Marked as a Bitcoin Stamp, but the image could not be confirmed".into(),
            Self::ChecksumPartial => "Has a length and checksum, but part of the data is missing".into(),
            Self::Code => "A code or number rather than words".into(),
            Self::PrivateKey if count == 1 => "A private key in WIF format".into(),
            Self::PrivateKey => "64 hex digits, which could be a private key or a transaction ID".into(),
            Self::Mnemonic => format!("A mnemonic phrase of {count} words whose checksum matches"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub view: View,
    pub level: Level,
    pub kind: Kind,
    pub mime: Option<String>,
    pub source: Source,
    /// Byte range inside the source stream.
    pub start: u32,
    pub len: u32,
    pub encoding: Encoding,
    pub reason: Reason,
    pub count: u32,
    pub preview: String,
    /// Identifies equal text, to spot what repeats across blocks.
    pub text_key: Option<i64>,
    /// Another inscription this one points to.
    pub link: Option<String>,
    /// How many separate fields the bytes came from.
    pub parts: u32,
}

impl Finding {
    pub fn end(&self) -> u32 {
        self.start + self.len
    }
}
