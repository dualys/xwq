pub fn hash(content: &[u8]) -> String {
    let hash_hex = blake3::hash(content).to_hex();
    format!("{}.dwx", &hash_hex[..7])
}
