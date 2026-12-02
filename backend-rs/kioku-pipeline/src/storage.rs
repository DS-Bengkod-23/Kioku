//! Unduh rekaman dari MinIO/R2 ke file sementara, dialirkan (tidak dimuat utuh ke RAM).

use crate::config::Config;
use crate::errors::{ErrorKind, PipelineError};
use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};
use std::path::{Path, PathBuf};

pub struct Storage {
    client: aws_sdk_s3::Client,
    bucket: String,
}

impl Storage {
    pub fn new(cfg: &Config) -> Self {
        let scheme = if cfg.minio_secure { "https" } else { "http" };
        let conf = aws_sdk_s3::config::Builder::new()
            .behavior_version(BehaviorVersion::latest())
            .endpoint_url(format!("{scheme}://{}", cfg.minio_endpoint))
            .region(Region::new("us-east-1"))
            .credentials_provider(Credentials::new(&cfg.minio_access_key, &cfg.minio_secret_key, None, None, "kioku-env"))
            .force_path_style(true)
            .build();
        Self { client: aws_sdk_s3::Client::from_conf(conf), bucket: cfg.minio_bucket.clone() }
    }

    /// Salin objek `key` ke `dest`.
    pub async fn download(&self, key: &str, dest: &Path) -> Result<(), PipelineError> {
        let infra = |e: String| PipelineError::new(ErrorKind::Infra, e);
        let obj = self
            .client
            .get_object()
            .bucket(&self.bucket)
            .key(key)
            .send()
            .await
            .map_err(|e| infra(format!("{}", aws_sdk_s3::error::DisplayErrorContext(e))))?;
        let mut reader = obj.body.into_async_read();
        let mut file = tokio::fs::File::create(dest).await.map_err(|e| infra(e.to_string()))?;
        tokio::io::copy(&mut reader, &mut file).await.map_err(|e| infra(e.to_string()))?;
        Ok(())
    }
}

/// Path file sementara berakhiran `.{ext}`, ext diambil dari kunci objek seperti
/// `file_url.rsplit(".", 1)[-1].lower()` di process_recording.py ("bin" kalau tanpa titik).
pub fn temp_path_for(key: &str) -> PathBuf {
    let ext = match key.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => "bin".to_string(),
    };
    std::env::temp_dir().join(format!("kioku-{}.{ext}", uuid::Uuid::new_v4().simple()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_path_keeps_lowercased_extension() {
        assert!(temp_path_for("recordings/a/b.M4A").to_str().unwrap().ends_with(".m4a"));
        assert!(temp_path_for("recordings/a/noext").to_str().unwrap().ends_with(".bin"));
    }
}
