use super::{CbzGenerator, Generator, RawGenerator};
use std::path::PathBuf;
use thasia_core::prelude::{
    ChapterIdentifier, DiscoveredImage, ParsedImage, ProcessedImage, ProcessingStats,
};

fn image() -> ProcessedImage {
    ProcessedImage {
        parsed_data: ParsedImage {
            source: DiscoveredImage {
                absolute_path: PathBuf::from("page.png"),
                relative_path: "page.png".into(),
            },
            identifier: ChapterIdentifier {
                volume: Some(1),
                chapter: Some(1.0),
            },
            page_number: 0.0,
            is_cover: true,
        },
        image_data: vec![1, 2, 3, 4],
        ext: "png".into(),
        width: 1,
        height: 1,
        stats: ProcessingStats::default(),
    }
}

#[tokio::test]
async fn dropping_cbz_preserves_existing_output() {
    let output = tempfile::tempdir().unwrap();
    let final_path = output.path().join("Volume 1.cbz");
    tokio::fs::write(&final_path, b"previous").await.unwrap();

    let mut generator = CbzGenerator::new();
    generator.init(output.path(), "Volume 1").await.unwrap();
    generator.add_page(image()).await.unwrap();
    drop(generator);

    assert_eq!(tokio::fs::read(final_path).await.unwrap(), b"previous");
}

#[tokio::test]
async fn finalized_cbz_replaces_existing_output() {
    let output = tempfile::tempdir().unwrap();
    let final_path = output.path().join("Volume 1.cbz");
    tokio::fs::write(&final_path, b"previous").await.unwrap();

    let mut generator: Box<dyn Generator> = Box::new(CbzGenerator::new());
    generator.init(output.path(), "Volume 1").await.unwrap();
    generator.add_page(image()).await.unwrap();
    generator.finalize().await.unwrap();

    assert_eq!(&tokio::fs::read(final_path).await.unwrap()[..2], b"PK");
}

#[tokio::test]
async fn raw_output_replaces_the_whole_previous_directory() {
    let output = tempfile::tempdir().unwrap();
    let final_path = output.path().join("Volume 1");
    tokio::fs::create_dir(&final_path).await.unwrap();
    tokio::fs::write(final_path.join("stale.txt"), b"stale")
        .await
        .unwrap();

    let mut generator: Box<dyn Generator> = Box::new(RawGenerator::new());
    generator.init(output.path(), "Volume 1").await.unwrap();
    generator.add_page(image()).await.unwrap();
    generator.finalize().await.unwrap();

    assert!(!final_path.join("stale.txt").exists());
    assert!(final_path.join("page_0001.png").exists());
}
