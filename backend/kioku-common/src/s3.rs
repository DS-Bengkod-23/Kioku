//! Klien S3 untuk MinIO (dev) / Cloudflare R2 (prod), sama dengan `boto3.client("s3", endpoint_url=...)`
//! di `backend/app/services/storage.py`: path-style, region `us-east-1`, kredensial statis dari `.env`.

use aws_sdk_s3::config::{BehaviorVersion, Credentials, Region};

pub fn client(endpoint: &str, secure: bool, access_key: &str, secret_key: &str) -> aws_sdk_s3::Client {
    let scheme = if secure { "https" } else { "http" };
    let conf = aws_sdk_s3::config::Builder::new()
        .behavior_version(BehaviorVersion::latest())
        .endpoint_url(format!("{scheme}://{endpoint}"))
        .region(Region::new("us-east-1"))
        .credentials_provider(Credentials::new(access_key, secret_key, None, None, "kioku-env"))
        .force_path_style(true)
        .build();
    aws_sdk_s3::Client::from_conf(conf)
}
