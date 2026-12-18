use super::*;
use russh_sftp::protocol::{Attrs, Data, Handle};
use tokio::fs;

struct TestServer {
    content: Arc<Vec<u8>>,
    fail_at: Option<u64>,
}

impl russh_sftp::server::Handler for TestServer {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn stat(&mut self, id: u32, _: String) -> Result<Attrs, StatusCode> {
        let mut attrs = FileAttributes::default();
        attrs.size = Some(self.content.len() as u64);
        attrs.mtime = Some(123);
        attrs.atime = Some(123);
        Ok(Attrs { id, attrs })
    }

    async fn open(
        &mut self,
        id: u32,
        handle: String,
        _: OpenFlags,
        _: FileAttributes,
    ) -> Result<Handle, StatusCode> {
        Ok(Handle { id, handle })
    }

    async fn read(
        &mut self,
        id: u32,
        _: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, StatusCode> {
        if self.fail_at == Some(offset) {
            return Err(StatusCode::Failure);
        }
        // Force multiple short replies for every full block.
        let start = offset as usize;
        let end = start + len.min(8192) as usize;
        Ok(Data {
            id,
            data: self.content[start..end].to_vec(),
        })
    }
}

#[tokio::test]
async fn failed_block_never_leaves_a_hole_on_retry() -> Result<()> {
    let dest = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let local = dest.to_str().unwrap();
    let content = Arc::new((0..200_001).map(|i| (i % 251) as u8).collect::<Vec<_>>());
    let part = super::super::partial::path(
        local,
        "host",
        "/file",
        content.len() as u64,
        Some(123),
        true,
    )
    .unwrap();
    fs::write(&dest, b"original").await?;
    let failure = 65536;
    for fail_at in [Some(failure), None] {
        let (client, server) = tokio::io::duplex(1024 * 1024);
        russh_sftp::server::run(
            server,
            TestServer {
                content: content.clone(),
                fail_at,
            },
        )
        .await;
        let raw = RawSftpSession::new(client);
        raw.init().await?;
        let (events, mut received) = mpsc::unbounded_channel();
        let result = download_stream(
            &raw,
            "host",
            "/file",
            local,
            "file",
            "id",
            &events,
            &AtomicBool::new(false),
            true,
        )
        .await;
        if fail_at.is_some() {
            assert!(result.is_err());
            assert_eq!(fs::read(&dest).await?, b"original");
            assert_eq!(fs::read(&part).await?, &content[..failure as usize]);
            // The retry has to wait for that handle like a user would.
            super::super::partial::wait_until_unlocked(&part);
        } else {
            assert!(result?);
            assert!(
                matches!(received.try_recv(), Ok(SessionEvent::SftpTransfer { transferred, .. }) if transferred == failure)
            );
            assert_eq!(fs::read(&dest).await?, *content);
            assert!(!part.exists());
        }
    }
    fs::remove_file(dest).await?;
    Ok(())
}
