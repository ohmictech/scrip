//! config.toml, created next to the binary on first run.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    pub rpc: String,
    /// 0 = one thread per available core.
    pub threads: usize,
    /// Address credited in proofs. Empty = the wallet address.
    pub payout: String,
    /// Wallet file used to pay gas, relative to the config file.
    pub wallet: String,
    /// Scrip contract address. Defaults to the canonical deployment.
    #[serde(default = "default_contract")]
    pub contract: String,
    /// 0 = auto-pick from measured hashrate; otherwise the minimum leading zeros.
    pub floor: u8,
    /// When `floor` is 0, aim for roughly this many proofs per day.
    #[serde(default = "default_target_proofs")]
    pub target_proofs_per_day: f64,
    /// auto = measure CPU and GPU, keep the faster one. cpu / gpu force one
    /// engine; both runs them together on disjoint nonce ranges.
    #[serde(default = "default_device")]
    pub device: String,
    pub gas_ceiling_gwei: f64,
}

fn default_target_proofs() -> f64 {
    5.0
}

fn default_device() -> String {
    "auto".to_string()
}

/// Canonical Scrip deployment. Filled in automatically so a fresh install mines
/// without editing anything; on another chain, override `contract`.
pub const DEFAULT_CONTRACT: &str = "0x3DD0bD1c597916b7D89A172a0ba9ff82bC1aFFe2";

fn default_contract() -> String {
    DEFAULT_CONTRACT.to_string()
}

impl Config {
    pub fn template(wallet_address: &str) -> String {
        format!(
            r#"# Scrip miner configuration.
# Every value here can also be overridden with a flag: see `scrip-miner --help`.

# Ethereum JSON-RPC endpoint. The default is public and keyless; it is fine to
# start on, but use your own node for steady-state mining.
rpc = "https://ethereum-rpc.publicnode.com"

# Mining threads. 0 = every available core.
threads = 0

# Where mined tokens are credited. Proofs bind this address, so a relay cannot
# redirect them. Leave empty to use the wallet address below.
payout = "{wallet_address}"

# Hot key that pays gas. Created next to this file on first run. keep the balance low
wallet = "wallet.json"

# The Scrip contract address. Pre-filled with the canonical deployment.
contract = "{DEFAULT_CONTRACT}"

# Minimum rarity to submit. 0 = auto: measure this machine and pick a floor that
# yields about `target_proofs_per_day`. Set a number to force it.
floor = 0

# With floor = 0, aim for roughly this many proofs a day. Lower means bigger,
# rarer notes (less gas); higher means more, smaller ones.
target_proofs_per_day = 5.0

# Which engine grinds: auto (measure the CPU and the GPU, keep the faster one),
# cpu, gpu, or both (cpu and gpu together, on separate nonce ranges). GPU mining
# needs a binary built with the `gpu` feature; without one, auto uses the CPU.
# Values must be quoted. `scrip-miner --devices` lists what is available.
device = "auto"

# Never pay more than this for gas, in gwei. Proofs are held, not dropped, while
# gas is above the ceiling; a proof still unsubmitted at the epoch boundary dies.
gas_ceiling_gwei = 5.0
"#
        )
    }
}

/// Returns the config and whether it had to be created.
pub fn load_or_create(path: &Path, wallet_address: &str) -> Result<(Config, bool), String> {
    if !path.exists() {
        let text = Config::template(wallet_address);
        fs::write(path, &text).map_err(|e| format!("write {}: {e}", path.display()))?;
        let cfg: Config =
            toml::from_str(&text).map_err(|e| format!("parse generated config: {e}"))?;
        return Ok((cfg, true));
    }

    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let cfg: Config = toml::from_str(&text).map_err(|e| {
        // `device = both` is the natural way to write it and is not valid TOML.
        // Name the fix rather than leaving a column number to decode.
        let hint = if text.lines().any(|l| {
            let t = l.trim_start();
            !t.starts_with('#') && t.starts_with("device") && !t.contains('"')
        }) {
            "\nhint: the device value must be quoted, e.g. `device = \"both\"` (auto, cpu, gpu or both)"
        } else {
            ""
        };
        format!("parse {}: {e}{hint}", path.display())
    })?;
    Ok((cfg, false))
}

/// True when an existing config file names `key` itself.
///
/// Serde fills missing keys from defaults, which means a config created before a
/// setting existed keeps working but never shows that setting, so the option is
/// undiscoverable. Callers use this to say so rather than to rewrite the file:
/// silently editing a user's config is worse than telling them once.
pub fn mentions_key(path: &Path, key: &str) -> bool {
    match fs::read_to_string(path) {
        Ok(text) => text.lines().any(|l| {
            let t = l.trim_start();
            !t.starts_with('#') && t.starts_with(key) && t[key.len()..].trim_start().starts_with('=')
        }),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_and_carries_the_canonical_contract() {
        let text = Config::template("0x0000000000000000000000000000000000000001");
        let cfg: Config = toml::from_str(&text).expect("generated template is valid toml");
        assert_eq!(cfg.contract, DEFAULT_CONTRACT);
        assert_eq!(cfg.floor, 0, "floor 0 means auto");
    }

    #[test]
    fn mentions_key_ignores_comments_and_prefixes() {
        let dir = std::env::temp_dir().join("scrip-cfg-test");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("c.toml");
        fs::write(&path, "# device = \"gpu\"\ndevices = 2\ndevice = \"both\"\n").unwrap();

        assert!(mentions_key(&path, "device"), "an uncommented assignment counts");
        assert!(!mentions_key(&path, "dev"), "a prefix of another key must not match");
        assert!(!mentions_key(&path, "missing"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn contract_falls_back_when_the_key_is_missing() {
        let text = r#"
rpc = "https://example.invalid"
threads = 2
payout = ""
wallet = "wallet.json"
floor = 0
target_proofs_per_day = 5.0
gas_ceiling_gwei = 5.0
"#;
        let cfg: Config = toml::from_str(text).expect("parses without a contract key");
        assert_eq!(cfg.contract, DEFAULT_CONTRACT);
    }

    #[test]
    fn an_explicit_contract_is_kept() {
        let text = r#"
rpc = "https://example.invalid"
threads = 2
payout = ""
wallet = "wallet.json"
contract = "0x0000000000000000000000000000000000000002"
floor = 0
gas_ceiling_gwei = 5.0
"#;
        let cfg: Config = toml::from_str(text).expect("parses");
        assert_eq!(cfg.contract, "0x0000000000000000000000000000000000000002");
    }
}
