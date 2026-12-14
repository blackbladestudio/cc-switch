use super::*;
use image::DynamicImage;

fn fixture() -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(3, 2)
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();
    buf.into_inner()
}

#[test]
fn dimensions() {
    for valid in ["1024x1024", "2048x1152", "auto", "3840x2160"] {
        assert_eq!(size(valid).unwrap(), valid)
    }
    for invalid in [
        "0x0",
        "1x1024",
        "1024x1025",
        "64x64",
        "3200x3200",
        "4294967295x1",
        "2K",
    ] {
        assert!(size(invalid).is_err())
    }
}

#[test]
fn generation_and_edit_request_shapes() {
    let client = client().unwrap();
    let args = Drawing {
        prompt: "小茶壶".into(),
        size: None,
        quality: "low".into(),
        output: None,
    };
    let req = build_request(&client, &args, None)
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(
        req.url().as_str(),
        "https://apiconsole.blackblade.com/v1/images/generations"
    );
    let json: Value = serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
    assert_eq!(
        json,
        json!({"model":"gpt-image-2","prompt":"小茶壶","quality":"low","size":"1024x1024","n":1})
    );
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("不向上游泄露文件名.png");
    fs::write(&src, b"not an image").unwrap();
    assert!(build_request(&client, &args, Some(&src)).is_err());
    fs::write(&src, fixture()).unwrap();
    let mut req = build_request(&client, &args, Some(&src))
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(req.url().path(), "/v1/images/edits");
    let body = req.body_mut().as_mut().unwrap().buffer().unwrap();
    let form = String::from_utf8_lossy(body);
    assert!(form.contains("name=\"image\"; filename=\"input.png\""));
    assert!(form.contains("小茶壶") && form.contains("name=\"size\"\r\n\r\nauto"));
    assert!(!form.contains("不向上游泄露文件名"));
}

#[test]
fn no_clobber_even_if_destination_appears_during_request() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("测试 图.png");
    let out = Some(path.as_path());
    let tmp = output_temp(out).unwrap();
    fs::write(&path, "existing").unwrap();
    assert!(output_temp(out).is_err());
    let data = json!({"data":[{"b64_json":STANDARD.encode(fixture())}]});
    let result = save(&data, tmp, out).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"existing");
    assert_eq!(
        fs::read(result["path"].as_str().unwrap()).unwrap(),
        fixture()
    );
    assert_eq!(result["width"], 3);
}

#[test]
fn invalid_gateway_image_creates_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.png");
    for data in [
        json!({}),
        json!({"data":[{"b64_json":"!!!"}]}),
        json!({"data":[{"b64_json":"dGVzdA=="}]}),
    ] {
        assert!(save(&data, output_temp(Some(&path)).unwrap(), Some(&path)).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
