//! Readable text that is routine rather than a message.

/// Parts of coinbase tags left by mining pools and software.
const POOLS: &[&str] = &[
    "/p2sh/",
    "/viabtc",
    "/btc.com/",
    "/btc.top/",
    "/btcc/",
    "/bw pool/",
    "/bixin",
    "/canoe",
    "/hathor",
    "/kncminer",
    "/nya/",
    "/nicehash",
    "/ocean.xyz",
    "/poolin",
    "/slush/",
    "/sbicrypto",
    "/telco",
    "/ukrpool",
    "/ec8/",
    "/eb1/",
    "/ad1/",
    "/eb16",
    "/bip",
    "/buip",
    "/cz",
    "/dcex/",
    "/dpool",
    "/emcd",
    "/foundry",
    "/haobtc",
    "/huobi",
    "/mara",
    "/prohashing",
    "/rawpool",
    "/secpool",
    "/spiderpool",
    "/stratum",
    "/tatmas",
    "/tigerpool",
    "/whitepool",
    "/binance",
    "/1thash",
    "/sigmapool",
    "/wayi",
    "/okkong",
    "/58coin",
    "antpool",
    "bitfury",
    "bitminter",
    "btcguild",
    "btc guild",
    "bitclub",
    "bitparking",
    "bravo-mining",
    "btcchina",
    "cgminer",
    "ckpool",
    "coinlab",
    "deepbit",
    "eclipsemc",
    "eligius",
    "eobot",
    "f2pool",
    "ghash.io",
    "gbminers",
    "kano",
    "mega bigpower",
    "megabigpower",
    "mined by",
    "mmpool",
    "multipool",
    "nodestratum",
    "ozcoin",
    "ozco.in",
    "pool.bitcoin",
    "polmine",
    "simplecoin",
    "slushpool",
    "solo.ck",
    "tangpool",
    "triplemining",
    "ultimus",
    "ultimuspool",
    "xbtc.exx",
    "yourbtc.net",
    "zpool",
    "braiins",
    "ordinals.com/pool",
    "hhtt",
    "rsk",
    "bitcoin.com",
    "btpool",
    "taal",
    "minerium",
    "connectbtc",
    "concoin",
    "luxor",
    "七彩神仙鱼",
    "digitalbtc",
    "havelock",
    "st mining",
    "asicminer",
    "nmcbit",
    "50btc",
    "public-pool",
    "/pool",
];

/// `OP_RETURN` prefixes used by protocols and services.
const PROTOCOLS: &[&str] = &[
    "omni",
    "id;",
    "docproof",
    "ascribespool",
    "bernstein",
    "factom!!",
    "fa0",
    "komodo",
    "rskblock:",
    "swap:",
    "refund:",
    "out:",
    "=:",
    "+:",
    "-:",
    "add:",
    "withdraw:",
    "migrate:",
    "noop:",
    "ragnarok:",
    "yggdrasil",
    "s:btc",
    "cntrprty",
    "epobc",
    "eternitywall",
    "ewa ",
    "spk",
    "stampery",
    "origmy",
    "proveb",
    "lalala",
    "blocksign",
    "notary:",
    "opret",
    "colu",
    "cc\u{2}",
    "oa\u{1}",
    "remembr",
    "provbit",
    "coinspark",
    "crypcoin",
    "monegraph",
    "bitproof",
    "stacks",
    "id$",
    "id?",
    "id+",
    "id:",
    "x2",
    "syscoin",
    "veriblock",
    "vtb",
    "kot",
    "surtax",
    "bbn",
    "eigen",
    "botanix",
    "zeta",
    "maya",
    "tron:",
    "exsat",
    "acl:",
    "ord:",
    "bitvm",
    "hemi",
    "babylon",
    "delegate",
    "consolidat",
    "to:",
    "from:",
    "brc20prog",
    "charley loves heidi",
    "coredao",
    "core\u{1}",
    "satp",
    "deposit:",
    "sat+",
    "b2mint",
    "bridge",
];

/// The length of a tag a service put in front of a message someone wrote, such as Eternity Wall's
/// `EW `, whose first messages left out the space, or ProofOfWork.Me's `pwm1:m:`.
pub fn message_tag(text: &[u8]) -> usize {
    match text {
        [b'E', b'W', b' ', ..] => 3,
        [b'E', b'W', upper, lower, ..] if upper.is_ascii_uppercase() && lower.is_ascii_lowercase() => 2,
        [b'p', b'w', letter, digit, b':', rest @ ..] if letter.is_ascii_lowercase() && digit.is_ascii_digit() => {
            let name = rest.iter().take(12).take_while(|b| b.is_ascii_lowercase()).count();
            if name > 0 && rest.get(name) == Some(&b':') { 5 + name + 1 } else { 0 }
        }
        _ => 0,
    }
}

pub fn is_pool_tag(lower: &str) -> bool {
    POOLS.iter().any(|tag| lower.contains(tag))
}

pub fn is_protocol(lower: &str) -> bool {
    PROTOCOLS.iter().any(|tag| lower.starts_with(tag)) || lower.get(3..7) == Some(":to:")
}

/// Whether stored data starts with a protocol's marker, which can hold bytes that are not text,
/// such as Open Assets' `OA` and version. Text further in is then part of the record.
pub fn is_protocol_data(data: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&data[..data.len().min(16)]).to_lowercase();
    is_protocol(&head)
}

/// Protocols that store records in fake public keys without scrambling them, by their marker.
const KEY_PROTOCOLS: &[(&[u8], &str)] = &[(b"CHANCECO", "Chancecoin")];

/// The protocol whose marker is in data read from fake public keys.
pub fn key_protocol(data: &[u8]) -> Option<&'static str> {
    KEY_PROTOCOLS.iter().find(|(marker, _)| data.windows(marker.len()).any(|w| w == *marker)).map(|(_, name)| *name)
}

/// The start of an Atomicals mint, which carries fixed field names and codes.
pub fn is_atomical(script: &[u8]) -> bool {
    script.windows(7).any(|w| w == b"\x00\x63\x04atom")
}
