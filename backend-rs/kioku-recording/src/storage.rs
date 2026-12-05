//! Objek rekaman di MinIO/R2, sama dengan fungsi di `backend/app/services/storage.py`
//! (`upload_file`, `get_file_stream`, `put_bytes`, `get_bytes`, `list_objects`, `delete_prefix`,
//! `delete_file`). Seperti `get_minio_client()` Python, tiap operasi memastikan bucket ada dulu.

use std::path::Path;

use anyhow::{anyhow, Result};
use aws_sdk_s3::error::{DisplayErrorContext, SdkError};
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{Delete, ObjectIdentifier};

#[derive(Clone)]
pub struct RecStorage {
    client: aws_sdk_s3::Client,
    bucket: String,
}

/// Objek tidak ada / ditolak server (botocore `ClientError` → `FileNotFoundError` di Python).
#[derive(Debug)]
pub struct NotFound;

fn is_service_error<E>(e: &SdkError<E>) -> bool {
    matches!(e, SdkError::ServiceError(_))
}

fn ctx<E: std::error::Error + Send + Sync + 'static>(e: SdkError<E>) -> anyhow::Error {
    anyhow!("{}", DisplayErrorContext(e))
}

impl RecStorage {
    pub fn new(endpoint: &str, secure: bool, access_key: &str, secret_key: &str, bucket: &str) -> Self {
        RecStorage { client: kioku_common::s3::client(endpoint, secure, access_key, secret_key), bucket: bucket.into() }
    }

    /// `_ensure_bucket_exists`: head_bucket, kalau ditolak → create_bucket (penolakan diabaikan).
    async fn ensure_bucket(&self) -> Result<()> {
        match self.client.head_bucket().bucket(&self.bucket).send().await {
            Ok(_) => Ok(()),
            Err(e) if is_service_error(&e) => match self.client.create_bucket().bucket(&self.bucket).send().await {
                Ok(_) => Ok(()),
                Err(e) if is_service_error(&e) => Ok(()),
                Err(e) => Err(ctx(e)),
            },
            Err(e) => Err(ctx(e)),
        }
    }

    /// `upload_file`: kunci `recordings/{meeting_id}/{uuid4}.{ext}`; isi dialirkan dari file.
    pub async fn upload_recording(&self, meeting_id: uuid::Uuid, ext: &str, file: &Path) -> Result<String> {
        let key = format!("recordings/{meeting_id}/{}.{ext}", uuid::Uuid::new_v4());
        self.ensure_bucket().await?;
        let body = ByteStream::from_path(file).await?;
        // boto3 put_object tanpa ContentType mengirim "binary/octet-stream".
        self.client
            .put_object()
            .bucket(&self.bucket)
            .key(&key)
            .content_type("binary/octet-stream")
            .body(body)
            .send()
            .await
            .map_err(ctx)?;
        Ok(key)
    }

    /// `put_bytes(key, data)`.
    pub async fn put_bytes(&self, key: &str, data: Vec<u8>) -> Result<()> {
        self.ensure_bucket().await?;
        self.client
            .put_object()
            .bucket(&self.bucket)
            .key(key)
            .content_type("binary/octet-stream")
            .body(ByteStream::from(data))
            .send()
            .await
            .map_err(ctx)?;
        Ok(())
    }

    /// `get_file_stream(key)`: (isi dialirkan, ukuran). Ditolak server → `NotFound`.
    pub async fn get_stream(&self, key: &str) -> Result<std::result::Result<ByteStream, NotFound>> {
        self.ensure_bucket().await?;
        match self.client.get_object().bucket(&self.bucket).key(key).send().await {
            Ok(o) => Ok(Ok(o.body)),
            Err(e) if is_service_error(&e) => {
                tracing::error!("Gagal membaca objek storage {key}: {}", DisplayErrorContext(e));
                Ok(Err(NotFound))
            }
            Err(e) => Err(ctx(e)),
        }
    }

    /// `get_bytes(key)`: objek kecil (satu potongan rekaman) dibaca utuh.
    pub async fn get_bytes(&self, key: &str) -> Result<std::result::Result<Vec<u8>, NotFound>> {
        match self.get_stream(key).await? {
            Ok(body) => Ok(Ok(body.collect().await?.into_bytes().to_vec())),
            Err(nf) => Ok(Err(nf)),
        }
    }

    /// `list_objects(prefix)`: (kunci, ukuran) terurut menurut kunci.
    pub async fn list_objects(&self, prefix: &str) -> Result<Vec<(String, i64)>> {
        self.ensure_bucket().await?;
        let mut found = Vec::new();
        let mut pages = self.client.list_objects_v2().bucket(&self.bucket).prefix(prefix).into_paginator().send();
        while let Some(page) = pages.next().await {
            let page = page.map_err(ctx)?;
            for o in page.contents() {
                found.push((o.key().unwrap_or_default().to_string(), o.size().unwrap_or(0)));
            }
        }
        found.sort();
        Ok(found)
    }

    /// `delete_prefix(prefix)`: batch 1000 kunci; penolakan server hanya dicatat.
    pub async fn delete_prefix(&self, prefix: &str) -> Result<()> {
        let keys: Vec<String> = self.list_objects(prefix).await?.into_iter().map(|(k, _)| k).collect();
        self.ensure_bucket().await?;
        for batch in keys.chunks(1000) {
            let objects = batch.iter().map(|k| ObjectIdentifier::builder().key(k).build()).collect::<Result<Vec<_>, _>>()?;
            let delete = Delete::builder().set_objects(Some(objects)).quiet(true).build()?;
            match self.client.delete_objects().bucket(&self.bucket).delete(delete).send().await {
                Ok(_) => {}
                Err(e) if is_service_error(&e) => {
                    tracing::warn!("Gagal menghapus {} objek storage berawalan {prefix}: {}", batch.len(), DisplayErrorContext(e))
                }
                Err(e) => return Err(ctx(e)),
            }
        }
        Ok(())
    }

    /// `delete_file(key)`: penolakan server hanya dicatat; gagal menghubungi server → error.
    pub async fn delete_file(&self, key: &str) -> Result<()> {
        self.ensure_bucket().await?;
        match self.client.delete_object().bucket(&self.bucket).key(key).send().await {
            Ok(_) => Ok(()),
            Err(e) if is_service_error(&e) => {
                tracing::warn!("Gagal menghapus objek storage {key}: {}", DisplayErrorContext(e));
                Ok(())
            }
            Err(e) => Err(ctx(e)),
        }
    }
}
