use super::*;

/// A 2×3 PNG's first bytes: the signature and its header chunk.
fn png() -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    bytes.extend_from_slice(&[0, 0, 0, 13]);
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&2u32.to_be_bytes());
    bytes.extend_from_slice(&3u32.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes
}

fn kind(media_type: MediaType) -> BlobKind {
    BlobKind {
        media_type,
        width: 0,
        height: 0,
    }
}

#[test]
fn an_image_is_known_by_its_first_bytes_with_its_pixels() {
    assert_eq!(
        file(&png(), "whatever.txt"),
        Ok(BlobKind {
            media_type: MediaType::PNG,
            width: 2,
            height: 3
        })
    );
    assert_eq!(
        file(b"GIF89a\x04\x00\x05\x00\x80\x00\x00\x00", "").map(|k| k.media_type),
        Ok(MediaType::GIF)
    );
    assert_eq!(file(b"", "a.png"), Err(BlobRefused::Empty));
    let mut big = png();
    big.resize(MAX_BLOB_BYTES + 1, 0);
    assert_eq!(
        file(&big, "big.png"),
        Err(BlobRefused::TooLarge {
            size: MAX_BLOB_BYTES + 1,
            limit: MAX_BLOB_BYTES,
        })
    );
}

#[test]
fn any_other_file_is_known_by_its_signature_else_its_name_else_it_is_bytes() {
    let pdf = file(b"%PDF-1.7 a document", "report.bin").map(|k| k.media_type);
    assert_eq!(pdf, Ok("application/pdf".parse().unwrap()));
    let csv = file(b"a,b\n1,2\n", "rows.csv").map(|k| k.media_type);
    assert_eq!(csv, Ok("text/csv".parse().unwrap()));
    let svg = file(b"<svg xmlns='http://www.w3.org/2000/svg'/>", "logo.svg").unwrap();
    assert!(
        !svg.media_type.is_image(),
        "an SVG is downloaded, never shown"
    );
    let unknown = file(b"\x00\x01\x02 no signature", "dump").map(|k| k.media_type);
    assert_eq!(unknown, Ok(MediaType::octet_stream()));
}

#[test]
fn an_id_is_a_lowercase_sha256_and_a_media_type_is_type_and_subtype() {
    let id = BlobId::of_digest(&[0xab; 32]);
    assert_eq!(id.as_str().len(), 64);
    assert_eq!(id.as_str().parse::<BlobId>(), Ok(id.clone()));
    assert!("AB".repeat(32).parse::<BlobId>().is_err());
    assert!("ab".parse::<BlobId>().is_err());
    assert_eq!("Image/WebP".parse::<MediaType>(), Ok(MediaType::WEBP));
    assert_eq!(
        "image/svg+xml".parse::<MediaType>().map(|m| m.to_string()),
        Ok("image/svg+xml".to_string())
    );
    assert!("text".parse::<MediaType>().is_err());
    assert!("text/plain; charset=utf-8".parse::<MediaType>().is_err());
}

#[test]
fn a_message_is_kept_as_its_putter_declares_it_and_another_declared_type_is_refused() {
    let kept = blob(b"\x08\x01", "application/x-protobuf", "").unwrap();
    assert_eq!(kept, kind(MediaType::PROTOBUF));
    assert_eq!(blob(&png(), "", "").unwrap().media_type, MediaType::PNG);
    assert_eq!(
        blob(b"", "application/x-protobuf", ""),
        Err(BlobRefused::Empty)
    );
    assert!(matches!(
        blob(b"x", "text/plain", "a.txt"),
        Err(BlobRefused::MediaType(_))
    ));
}

#[test]
fn a_text_is_read_in_parts_of_characters_and_a_small_image_whole() {
    let text = "ab\u{1f600}cd";
    let first = part(
        &kind(MediaType::octet_stream()),
        text.as_bytes(),
        0,
        Some(3),
    )
    .unwrap();
    assert_eq!(
        first,
        BlobPart::Text {
            text: "ab\u{1f600}".to_string(),
            offset: 0,
            next: Some(3),
            total: 5
        }
    );
    let last = part(&kind(MediaType::octet_stream()), text.as_bytes(), 3, None).unwrap();
    assert!(matches!(last, BlobPart::Text { next: None, ref text, .. } if text == "cd"));
    assert_eq!(
        part(&kind(MediaType::octet_stream()), text.as_bytes(), 5, None),
        Err(BlobRefused::Offset {
            offset: 5,
            total: 5
        })
    );
    assert_eq!(
        part(&kind(MediaType::PNG), &png(), 0, None),
        Ok(BlobPart::Image)
    );
}

#[test]
fn a_binary_file_is_read_in_parts_of_bytes_and_a_large_image_too() {
    let bytes = [0xff_u8, 0xfe, 0x00, 0x01];
    let first = part(&kind(MediaType::octet_stream()), &bytes, 0, Some(3)).unwrap();
    assert_eq!(
        first,
        BlobPart::Bytes {
            bytes: vec![0xff, 0xfe, 0x00],
            offset: 0,
            next: Some(3),
            total: 4
        }
    );
    let mut large = png();
    large.resize(MAX_SHOWN_IMAGE_BYTES + 1, 0);
    let shown = part(&kind(MediaType::PNG), &large, 0, None).unwrap();
    assert!(matches!(shown, BlobPart::Bytes { total, .. } if total == MAX_SHOWN_IMAGE_BYTES + 1));
}
