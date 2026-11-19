use data_encoding::{BASE32, BASE32_NOPAD};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use std::time::{SystemTime, UNIX_EPOCH};
use url::Url;

type HmacSha1 = Hmac<Sha1>;
type HmacSha256 = Hmac<Sha256>;
type HmacSha512 = Hmac<Sha512>;

fn default_digits() -> u32 {
    6
}

fn default_period() -> u64 {
    30
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Algorithm {
    SHA1,
    SHA256,
    SHA512,
}

impl Default for Algorithm {
    fn default() -> Self {
        Algorithm::SHA1
    }
}

impl Algorithm {
    pub fn from_str_loose(s: &str) -> Self {
        let clean = s.replace('-', "").to_uppercase();
        match clean.as_str() {
            "SHA256" => Algorithm::SHA256,
            "SHA512" => Algorithm::SHA512,
            _ => Algorithm::SHA1,
        }
    }

    #[allow(dead_code)]
    pub fn as_str(&self) -> &'static str {
        match self {
            Algorithm::SHA1 => "SHA1",
            Algorithm::SHA256 => "SHA256",
            Algorithm::SHA512 => "SHA512",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TotpAccount {
    pub id: String,
    pub issuer: String,
    pub account_name: String,
    pub secret: String,
    #[serde(default = "default_digits")]
    pub digits: u32,
    #[serde(default = "default_period")]
    pub period: u64,
    #[serde(default)]
    pub algorithm: Algorithm,
}

impl TotpAccount {
    pub fn new(
        issuer: impl Into<String>,
        account_name: impl Into<String>,
        secret: impl Into<String>,
        digits: u32,
        period: u64,
        algorithm: Algorithm,
    ) -> Result<Self, String> {
        let raw_secret = secret.into();
        let normalized_secret = normalize_base32(&raw_secret);
        // Validate secret can be decoded
        decode_base32(&normalized_secret)?;

        let digits = if digits == 0 || digits > 8 { 6 } else { digits };
        let period = if period == 0 { 30 } else { period };

        let issuer_str = issuer.into();
        let account_str = account_name.into();
        let id = format!("{}_{}_{}", issuer_str, account_str, SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis());

        Ok(Self {
            id,
            issuer: issuer_str,
            account_name: account_str,
            secret: normalized_secret,
            digits,
            period,
            algorithm,
        })
    }

    pub fn from_otpauth_url(url_str: &str) -> Result<Self, String> {
        let trimmed = url_str.trim();
        let url = Url::parse(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
        if !url.scheme().eq_ignore_ascii_case("otpauth") {
            return Err(format!("Expected otpauth scheme, got {}", url.scheme()));
        }
        
        let host = url.host_str().unwrap_or("").to_lowercase();
        if host == "hotp" {
            return Err("HOTP (counter-based) is not supported; only TOTP (time-based) tokens are supported".to_string());
        }
        if host != "totp" {
            return Err(format!("Expected totp host type, got {:?}", url.host_str()));
        }

        // Path is usually "/Issuer:account" or "/account"
        let path = url.path().trim_start_matches('/');
        let decoded_path = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .map_err(|e| format!("Invalid UTF-8 in URL path: {e}"))?;

        let mut issuer_from_path = String::new();
        let mut account_name = decoded_path.to_string();

        if let Some((iss, acc)) = decoded_path.split_once(':') {
            issuer_from_path = iss.trim().to_string();
            account_name = acc.trim().to_string();
        }

        let mut secret = String::new();
        let mut issuer_param = String::new();
        let mut algorithm = Algorithm::SHA1;
        let mut digits = 6u32;
        let mut period = 30u64;

        for (k, v) in url.query_pairs() {
            match k.as_ref() {
                "secret" => secret = v.to_string(),
                "issuer" => issuer_param = v.to_string(),
                "algorithm" => algorithm = Algorithm::from_str_loose(&v),
                "digits" => {
                    if let Ok(d) = v.parse::<u32>() {
                        digits = d;
                    }
                }
                "period" => {
                    if let Ok(p) = v.parse::<u64>() {
                        period = p;
                    }
                }
                _ => {}
            }
        }

        if secret.is_empty() {
            return Err("Missing secret parameter in otpauth URL".to_string());
        }

        let issuer = if !issuer_param.is_empty() {
            issuer_param
        } else if !issuer_from_path.is_empty() {
            issuer_from_path
        } else {
            "Authenticator".to_string()
        };

        if account_name.is_empty() {
            account_name = "Account".to_string();
        }

        Self::new(issuer, account_name, secret, digits, period, algorithm)
    }

    /// Generates code for current system time.
    /// Returns (formatted_code, remaining_seconds, progress_ratio)
    pub fn generate_current(&self) -> Result<(String, u64, f32), String> {
        let now_duration = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("System time error: {e}"))?;
        let now_secs = now_duration.as_secs();
        let now_millis = now_duration.subsec_millis() as u64;

        let period = if self.period == 0 { 30 } else { self.period };
        let code = self.generate_at(now_secs)?;

        let elapsed_in_period_millis = (now_secs % period) * 1000 + now_millis;
        let total_period_millis = period * 1000;
        let rem_millis = total_period_millis.saturating_sub(elapsed_in_period_millis);

        let rem_secs = (rem_millis + 999) / 1000;
        let progress = (rem_millis as f32 / total_period_millis as f32).clamp(0.0, 1.0);

        Ok((code, rem_secs, progress))
    }

    /// Generates raw code at given unix timestamp
    pub fn generate_at(&self, timestamp: u64) -> Result<String, String> {
        let key = decode_base32(&self.secret)?;
        let period = if self.period == 0 { 30 } else { self.period };
        let digits = if self.digits == 0 || self.digits > 8 { 6 } else { self.digits };

        let counter = timestamp / period;
        let counter_bytes = counter.to_be_bytes();

        let hash = match self.algorithm {
            Algorithm::SHA1 => {
                let mut mac = HmacSha1::new_from_slice(&key)
                    .map_err(|e| format!("HMAC initialization error: {e}"))?;
                mac.update(&counter_bytes);
                mac.finalize().into_bytes().to_vec()
            }
            Algorithm::SHA256 => {
                let mut mac = HmacSha256::new_from_slice(&key)
                    .map_err(|e| format!("HMAC initialization error: {e}"))?;
                mac.update(&counter_bytes);
                mac.finalize().into_bytes().to_vec()
            }
            Algorithm::SHA512 => {
                let mut mac = HmacSha512::new_from_slice(&key)
                    .map_err(|e| format!("HMAC initialization error: {e}"))?;
                mac.update(&counter_bytes);
                mac.finalize().into_bytes().to_vec()
            }
        };

        let offset = (hash[hash.len() - 1] & 0x0f) as usize;
        if offset + 4 > hash.len() {
            return Err("HMAC output too short for dynamic truncation".to_string());
        }

        let binary_code = ((hash[offset] as u32 & 0x7f) << 24)
            | ((hash[offset + 1] as u32 & 0xff) << 16)
            | ((hash[offset + 2] as u32 & 0xff) << 8)
            | (hash[offset + 3] as u32 & 0xff);

        let modulo = 10u32.pow(digits);
        let otp = binary_code % modulo;

        Ok(format!("{:0width$}", otp, width = digits as usize))
    }

    /// Formats code with a space in the middle for readability (e.g. "123 456" for 6 digits, "1234 5678" for 8 digits)
    pub fn format_code_display(code: &str) -> String {
        let len = code.len();
        if len == 6 {
            format!("{} {}", &code[..3], &code[3..])
        } else if len == 8 {
            format!("{} {}", &code[..4], &code[4..])
        } else {
            code.to_string()
        }
    }
}

pub fn normalize_base32(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_uppercase()
}

pub fn decode_base32(secret: &str) -> Result<Vec<u8>, String> {
    let clean = normalize_base32(secret);
    if clean.is_empty() {
        return Err("Secret key cannot be empty".to_string());
    }

    // Try without padding first
    if let Ok(data) = BASE32_NOPAD.decode(clean.trim_end_matches('=').as_bytes()) {
        return Ok(data);
    }

    // Try with padding
    let mut padded = clean.clone();
    while padded.len() % 8 != 0 {
        padded.push('=');
    }
    if let Ok(data) = BASE32.decode(padded.as_bytes()) {
        return Ok(data);
    }

    Err(format!("Invalid Base32 secret string: '{}'", secret))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rfc6238_sha1_vectors() {
        let base32_secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let totp8 = TotpAccount::new("RFC", "test", base32_secret, 8, 30, Algorithm::SHA1).unwrap();
        let totp6 = TotpAccount::new("RFC", "test", base32_secret, 6, 30, Algorithm::SHA1).unwrap();

        assert_eq!(totp8.generate_at(59).unwrap(), "94287082");
        assert_eq!(totp6.generate_at(59).unwrap(), "287082");

        assert_eq!(totp8.generate_at(1111111109).unwrap(), "07081804");
        assert_eq!(totp6.generate_at(1111111109).unwrap(), "081804");

        assert_eq!(totp8.generate_at(1111111111).unwrap(), "14050471");
        assert_eq!(totp6.generate_at(1111111111).unwrap(), "050471");

        assert_eq!(totp8.generate_at(1234567890).unwrap(), "89005924");
        assert_eq!(totp6.generate_at(1234567890).unwrap(), "005924");

        assert_eq!(totp8.generate_at(2000000000).unwrap(), "69279037");
        assert_eq!(totp6.generate_at(2000000000).unwrap(), "279037");
    }

    #[test]
    fn test_rfc6238_sha256_vectors() {
        let base32_sha256 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZA";
        let totp = TotpAccount::new("RFC", "sha256", base32_sha256, 8, 30, Algorithm::SHA256).unwrap();

        assert_eq!(totp.generate_at(59).unwrap(), "46119246");
        assert_eq!(totp.generate_at(1111111109).unwrap(), "68084774");
        assert_eq!(totp.generate_at(1111111111).unwrap(), "67062674");
        assert_eq!(totp.generate_at(1234567890).unwrap(), "91819424");
        assert_eq!(totp.generate_at(2000000000).unwrap(), "90698825");
    }

    #[test]
    fn test_rfc6238_sha512_vectors() {
        let base32_sha512 = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQGEZDGNA";
        let totp = TotpAccount::new("RFC", "sha512", base32_sha512, 8, 30, Algorithm::SHA512).unwrap();

        assert_eq!(totp.generate_at(59).unwrap(), "90693936");
        assert_eq!(totp.generate_at(1111111109).unwrap(), "25091201");
        assert_eq!(totp.generate_at(1111111111).unwrap(), "99943326");
        assert_eq!(totp.generate_at(1234567890).unwrap(), "93441116");
        assert_eq!(totp.generate_at(2000000000).unwrap(), "38618901");
    }

    #[test]
    fn test_otpauth_url_parsing() {
        let url = "otpauth://totp/Example:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=Example&algorithm=SHA1&digits=6&period=30";
        let acc = TotpAccount::from_otpauth_url(url).expect("Should parse URL successfully");

        assert_eq!(acc.issuer, "Example");
        assert_eq!(acc.account_name, "alice@example.com");
        assert_eq!(acc.secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(acc.digits, 6);
        assert_eq!(acc.period, 30);
        assert_eq!(acc.algorithm, Algorithm::SHA1);
    }

    #[test]
    fn test_formatting() {
        assert_eq!(TotpAccount::format_code_display("123456"), "123 456");
        assert_eq!(TotpAccount::format_code_display("12345678"), "1234 5678");
        assert_eq!(TotpAccount::format_code_display("123"), "123");
    }

    #[test]
    fn test_secret_normalization() {
        let messy = " jbsw-y3dp ehpk-3pxp== ";
        let acc = TotpAccount::new("Example", "alice", messy, 6, 30, Algorithm::SHA1).unwrap();
        assert_eq!(acc.secret, "JBSWY3DPEHPK3PXP==");
    }

    #[test]
    fn test_invalid_secrets() {
        assert!(TotpAccount::new("Test", "User", "", 6, 30, Algorithm::SHA1).is_err());
        assert!(TotpAccount::new("Test", "User", "INVALID!!!8990", 6, 30, Algorithm::SHA1).is_err());
    }

    #[test]
    fn test_invalid_otpauth_urls() {
        assert!(TotpAccount::from_otpauth_url("not_a_url").is_err());
        assert!(TotpAccount::from_otpauth_url("https://example.com/totp").is_err());
        assert!(TotpAccount::from_otpauth_url("otpauth://hotp/test?secret=JBSWY3DPEHPK3PXP").is_err());
        assert!(TotpAccount::from_otpauth_url("otpauth://totp/test").is_err()); // missing secret
    }

    #[test]
    fn test_algorithm_parsing() {
        assert_eq!(Algorithm::from_str_loose("SHA-256"), Algorithm::SHA256);
        assert_eq!(Algorithm::from_str_loose("sha-256"), Algorithm::SHA256);
        assert_eq!(Algorithm::from_str_loose("SHA256"), Algorithm::SHA256);
        assert_eq!(Algorithm::from_str_loose("sha-512"), Algorithm::SHA512);
        assert_eq!(Algorithm::from_str_loose("SHA-1"), Algorithm::SHA1);
        assert_eq!(Algorithm::from_str_loose("sha1"), Algorithm::SHA1);
    }

    #[test]
    fn test_edge_case_digits_and_period() {
        // Zero period and zero digits should be gracefully clamped without panics
        let mut acc = TotpAccount::new("Test", "Zero", "JBSWY3DPEHPK3PXP", 0, 0, Algorithm::SHA1).unwrap();
        assert_eq!(acc.digits, 6);
        assert_eq!(acc.period, 30);
        assert!(acc.generate_at(100).is_ok());

        // Even if deserialized with 0 or huge numbers
        acc.digits = 99;
        acc.period = 0;
        let (code, rem, prog) = acc.generate_current().unwrap();
        assert_eq!(code.len(), 6);
        assert!(rem <= 30);
        assert!(prog >= 0.0 && prog <= 1.0);
    }

    #[test]
    fn test_serde_defaults() {
        let json = r#"{"id":"1","issuer":"A","account_name":"B","secret":"JBSWY3DPEHPK3PXP"}"#;
        let acc: TotpAccount = serde_json::from_str(json).unwrap();
        assert_eq!(acc.digits, 6);
        assert_eq!(acc.period, 30);
        assert_eq!(acc.algorithm, Algorithm::SHA1);
    }
}
