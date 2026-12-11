//! Avatar di MinIO/R2, sama dengan `upload_avatar_file`, `get_avatar_url`, `delete_file` di
//! `backend/app/services/storage.py`.

use std::path::Path;

use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::primitives::ByteStream;
use uuid::Uuid;

use crate::config::S3Config;
use crate::fastapi::ApiError;

pub struct Storage {
    client: aws_sdk_s3::Client,
    bucket: String,
    secure: bool,
    public_endpoint: String,
}

/// Kegagalan dari server S3 (botocore `ClientError`) vs gagal menghubungi server (exception lain).
fn is_service_error<E>(e: &SdkError<E>) -> bool {
    matches!(e, SdkError::ServiceError(_))
}

fn internal<E: std::error::Error + Send + Sync + 'static>(e: SdkError<E>) -> ApiError {
    ApiError::internal(format!("{}", aws_sdk_s3::error::DisplayErrorContext(e)))
}

impl Storage {
    pub fn new(cfg: &S3Config) -> Self {
        Storage {
            client: kioku_common::s3::client(&cfg.endpoint, cfg.secure, &cfg.access_key, &cfg.secret_key),
            bucket: cfg.bucket.clone(),
            secure: cfg.secure,
            public_endpoint: cfg.public_endpoint.clone(),
        }
    }

    /// `get_avatar_url(key)`.
    pub fn avatar_url(&self, key: &str) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        format!("{scheme}://{}/{}/{key}", self.public_endpoint, self.bucket)
    }

    /// `_ensure_bucket_exists`: head_bucket, kalau ditolak server → create_bucket (penolakan diabaikan).
    async fn ensure_bucket(&self) -> Result<(), ApiError> {
        match self.client.head_bucket().bucket(&self.bucket).send().await {
            Ok(_) => Ok(()),
            Err(e) if is_service_error(&e) => match self.client.create_bucket().bucket(&self.bucket).send().await {
                Ok(_) => Ok(()),
                Err(e) if is_service_error(&e) => Ok(()),
                Err(e) => Err(internal(e)),
            },
            Err(e) => Err(internal(e)),
        }
    }

    /// `upload_avatar_file`: kunci `avatars/{user_id}/{uuid4}.{ext}`, policy public-read `avatars/*`
    /// dipasang ulang tiap upload (penolakan hanya dicatat), objek dikirim dari file (tidak dimuat ke RAM).
    pub async fn put_avatar(&self, user_id: Uuid, ext: &str, file: &Path) -> Result<String, ApiError> {
        let key = format!("avatars/{user_id}/{}.{ext}", Uuid::new_v4());
        self.ensure_bucket().await?;
        let policy = format!(
            r#"{{"Version": "2012-10-17", "Statement": [{{"Effect": "Allow", "Principal": {{"AWS": ["*"]}}, "Action": "s3:GetObject", "Resource": "arn:aws:s3:::{}/avatars/*"}}]}}"#,
            self.bucket
        );
        match self.client.put_bucket_policy().bucket(&self.bucket).policy(policy).send().await {
            Ok(_) => {}
            Err(e) if is_service_error(&e) => {
                tracing::warn!("Gagal set bucket policy public-read untuk avatars/*: {}", aws_sdk_s3::error::DisplayErrorContext(e))
            }
            Err(e) => return Err(internal(e)),
        }
        let body = ByteStream::from_path(file).await.map_err(|e| ApiError::internal(e.to_string()))?;
        // boto3 put_object tanpa ContentType mengirim "binary/octet-stream"; aws-sdk tidak mengirim apa pun.
        self.client.put_object().bucket(&self.bucket).key(&key).content_type("binary/octet-stream").body(body).send().await.map_err(internal)?;
        Ok(key)
    }

    /// `delete_file(key)`: penolakan server hanya dicatat; gagal menghubungi server → 500 (seperti Python).
    pub async fn delete_file(&self, key: &str) -> Result<(), ApiError> {
        match self.client.delete_object().bucket(&self.bucket).key(key).send().await {
            Ok(_) => Ok(()),
            Err(e) if is_service_error(&e) => {
                tracing::warn!("Gagal menghapus objek storage {key}: {}", aws_sdk_s3::error::DisplayErrorContext(e));
                Ok(())
            }
            Err(e) => Err(internal(e)),
        }
    }
}
