use anyhow::Result;
use serde_json::Value;

#[cfg(windows)]
fn protect(mut input: Vec<u8>, id: &str, encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let mut context = format!("Codial connection {id}").into_bytes();
    let blob = |data: &mut Vec<u8>| -> Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: data.len().try_into()?,
            pbData: data.as_mut_ptr(),
        })
    };
    let src = blob(&mut input)?;
    let entropy = blob(&mut context)?;
    let mut dst = CRYPT_INTEGER_BLOB::default();
    // SAFETY: src and entropy borrow buffers kept alive until the synchronous
    // call returns. Windows owns the resulting bytes until LocalFree below.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &src,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        anyhow::ensure!(
            ok != 0 && !dst.pbData.is_null(),
            "当前 Windows 用户无法保护或读取此数据库配置"
        );
        let bytes = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        Ok(bytes)
    }
}

pub fn encode(profile: &Value, _id: &str) -> Result<String> {
    if ["password", "dsn", "params"]
        .iter()
        .any(|key| !profile[*key].is_null())
    {
        #[cfg(windows)]
        {
            let encrypted = protect(serde_json::to_vec(profile)?, _id, true)?;
            return Ok(serde_json::json!({"dpapi":encrypted}).to_string());
        }
        #[cfg(not(windows))]
        anyhow::bail!("此平台请通过 CODIAL_DSN_ 环境变量引用含凭据的连接串");
    }
    Ok(profile.to_string())
}

pub fn decode(raw: &str, _id: &str) -> Result<Value> {
    let value: Value = serde_json::from_str(raw)?;
    if let Some(_encrypted) = value.get("dpapi") {
        #[cfg(windows)]
        {
            let bytes = serde_json::from_value(_encrypted.clone())?;
            return Ok(serde_json::from_slice(&protect(bytes, _id, false)?)?);
        }
        #[cfg(not(windows))]
        anyhow::bail!("此连接受 Windows 当前用户保护，请重新配置连接");
    }
    Ok(value)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn profiles_are_bound_to_the_connection() -> Result<()> {
        let profile = serde_json::json!({"driver":"custom","dsn":"standalone-test"});
        let stored = encode(&profile, "one")?;
        assert!(!stored.contains("standalone-test"));
        assert_eq!(decode(&stored, "one")?, profile);
        assert!(decode(&stored, "two").is_err());
        Ok(())
    }
}
