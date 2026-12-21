use super::*;

const MODELS: [&str; 4] = ["tripo-h3.1", "tripo-h3.5", "tripo-p1", "tripo-p2"];
const VIEWS: [&str; 4] = ["front", "left", "back", "right"];

#[derive(Subcommand)]
pub enum Command {
    /// 只查询团队模型目录，不生成
    Status,
    /// 提交一次生成请求并保存模型
    Generate(Generate),
    /// 仅查询和下载已有任务
    Resume {
        #[arg(long, value_parser = public_id)]
        task_id: String,
        #[arg(long, default_value = "output/modelgen")]
        output_dir: PathBuf,
    },
    /// 为当前用户安装或更新 $modelgen
    Install,
}

#[derive(Args)]
pub struct Generate {
    /// 文生 3D，与参考图互斥
    #[arg(long, required_unless_present = "image", conflicts_with_all = ["image", "left", "back", "right"])]
    prompt: Option<String>,
    /// 单张参考图或多视图的正面，支持本地 PNG 和 JPEG
    #[arg(long, visible_alias = "front", required_unless_present = "prompt")]
    image: Option<PathBuf>,
    /// 左侧图片，需提供正面
    #[arg(long, requires = "image")]
    left: Option<PathBuf>,
    /// 背面图片，需提供正面
    #[arg(long, requires = "image")]
    back: Option<PathBuf>,
    /// 右侧图片，需提供正面
    #[arg(long, requires = "image")]
    right: Option<PathBuf>,
    #[arg(long,default_value="tripo-h3.1",value_parser=MODELS)]
    model: String,
    /// 目标面数上限，默认由模型决定
    #[arg(long)]
    face_limit: Option<u32>,
    /// 生成四边面，支持 H3.1、P2
    #[arg(long)]
    quad: bool,
    /// 关闭贴图和 PBR，生成纯几何体
    #[arg(long, conflicts_with = "texture_quality")]
    no_texture: bool,
    /// 仅关闭 PBR 材质
    #[arg(long)]
    no_pbr: bool,
    #[arg(long, value_parser = ["fast","standard","detailed","extreme"])]
    texture_quality: Option<String>,
    /// H 系列可选高精度几何
    #[arg(long, value_parser = ["standard","detailed"])]
    geometry_quality: Option<String>,
    #[arg(long, default_value = "output/modelgen")]
    output_dir: PathBuf,
}

fn public_id(s: &str) -> Result<String, String> {
    if s.strip_prefix("task_")
        .is_some_and(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        Ok(s.to_owned())
    } else {
        Err("请使用 API Console 返回的完整 task_ 任务编号".into())
    }
}

fn options(args: &Generate) -> Result<Value> {
    let detailed = args.geometry_quality.as_deref() == Some("detailed");
    let limits = match args.model.as_str() {
        "tripo-h3.1" if args.quad => 1..=150000,
        "tripo-h3.1" => 1..=if detailed { 2000000 } else { 1500000 },
        "tripo-h3.5" if !args.quad => 1..=if detailed { 5000000 } else { 2000000 },
        "tripo-p1" if !args.quad => 50..=20000,
        "tripo-p2" => 48..=if args.quad { 25000 } else { 50000 },
        _ => bail!("四边面仅支持 tripo-h3.1 和 tripo-p2"),
    };
    let mut body = json!({
        "model": args.model,
        "texture": !args.no_texture,
        "pbr": !args.no_texture && !args.no_pbr
    });
    if let Some(text) = &args.prompt {
        ensure!(
            !text.trim().is_empty() && text.chars().count() <= 1024,
            "提示词需要 1 到 1024 个字符"
        );
        body["prompt"] = json!(text);
    }
    if let Some(n) = args.face_limit {
        ensure!(
            limits.contains(&n),
            "当前设置支持的面数范围为 {} 到 {}",
            limits.start(),
            limits.end()
        );
        body["face_limit"] = json!(n);
    }
    if args.quad {
        body["quad"] = json!(true);
    }
    if let Some(q) = &args.geometry_quality {
        ensure!(
            args.model.starts_with("tripo-h"),
            "仅 H 系列支持 geometry-quality"
        );
        body["geometry_quality"] = json!(q);
    }
    if let Some(q) = &args.texture_quality {
        body["texture_quality"] = json!(q);
    }
    Ok(body)
}

fn image_part(path: &Path) -> Result<multipart::Part> {
    ensure!(path.is_file(), "参考图必须是本地文件");
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(20 * MIB + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 20 * MIB as usize,
        "单张参考图不能超过 20 MiB"
    );
    let (format, _, _) = validate_image(&bytes)?;
    ensure!(
        matches!(format, ImageFormat::Jpeg | ImageFormat::Png),
        "Tripo 参考图仅支持 PNG 和 JPEG"
    );
    Ok(multipart::Part::bytes(bytes)
        .file_name(format!("input.{}", format.extensions_str()[0]))
        .mime_str(format.to_mime_type())?)
}

struct Gateway<'a> {
    client: &'a Client,
    token: &'a str,
    v1: &'a str,
    v3: &'a str,
}

impl Gateway<'_> {
    fn call(&self, req: RequestBuilder) -> Result<(Value, String)> {
        let (mut value, rid) = request(req, self.token)?;
        ensure!(
            value["code"] == 0 && value["data"].is_object(),
            "Tripo 返回异常 · {rid}"
        );
        Ok((value["data"].take(), rid))
    }

    fn submit(&self, args: &Generate, mut body: Value) -> Result<String> {
        // 所有视角均校验通过后才上传。只转交网关编号，不对外暴露文件路径。
        let mut images = Vec::new();
        for (view, path) in
            VIEWS
                .into_iter()
                .zip([&args.image, &args.left, &args.back, &args.right])
        {
            if let Some(path) = path {
                images.push((
                    view,
                    image_part(path).with_context(|| format!("请检查 {view} 参考图"))?,
                ));
            }
        }
        let action = match images.len() {
            0 => "text-to-model",
            1 => "image-to-model",
            _ => "multiview-to-model",
        };
        let mut views = Vec::new();
        for (view, part) in images {
            let req = self
                .client
                .post(format!("{}/files", self.v3))
                .timeout(Duration::from_secs(90))
                .multipart(multipart::Form::new().part("file", part));
            let (file, rid) = self.call(req).with_context(|| format!("{view} 上传失败"))?;
            let id = public_id(file["file_token"].as_str().unwrap_or_default())
                .map_err(|_| anyhow::anyhow!("无效的网关文件编号 · {rid}"))?;
            if action == "image-to-model" {
                body["input"] = json!(id);
            } else {
                views.push(json!({(view):id}));
            }
        }
        if !views.is_empty() {
            body["inputs"] = Value::Array(views);
        }
        let req = self
            .client
            .post(format!("{}/generation/{action}", self.v3))
            .timeout(Duration::from_secs(90))
            .json(&body);
        let (data, rid) = self
            .call(req)
            .context("提交结果不确定时请先核对 API Console 任务记录，勿重复生成")?;
        public_id(data["task_id"].as_str().unwrap_or_default())
            .map_err(|_| anyhow::anyhow!("未收到有效任务编号，请核对任务记录 · {rid}"))
    }

    fn download(&self, id: &str, key: &str) -> Result<reqwest::blocking::Response> {
        // 只向固定网关发送授权头。网关负责刷新 Tripo 签名和读取 CDN。
        let response = self
            .client
            .get(format!("{}/tasks/{id}/artifacts/{key}/content", self.v1))
            .bearer_auth(self.token)
            .send()?;
        ensure!(
            response.status() == StatusCode::OK,
            "{key} 下载失败 HTTP {}",
            response.status()
        );
        Ok(response)
    }

    fn wait(&self, id: &str, temp: NamedTempFile) -> Result<Value> {
        let start = Instant::now();
        loop {
            ensure!(
                start.elapsed() < Duration::from_secs(1800),
                "等待超时，可使用任务编号续查"
            );
            let req = self
                .client
                .get(format!("{}/tasks/{id}", self.v3))
                .timeout(Duration::from_secs(30));
            let (data, rid) = self.call(req)?;
            ensure!(data["task_id"] == id, "任务编号不匹配 · {rid}");
            match data["status"].as_str() {
                Some("queued" | "running") => std::thread::sleep(Duration::from_secs(8)),
                Some("success") => {
                    ensure!(data["files_expired"] != true, "文件已过期 · {rid}");
                    let path = save_model(self.download(id, "model")?, temp)?;
                    let mut result = json!({
                        "task_id": id,
                        "path": path,
                        "credits": data["credits_consumed"].as_f64(),
                        "request_id": rid
                    });
                    if data
                        .pointer("/output/rendered_image_url")
                        .is_some_and(Value::is_string)
                    {
                        match self
                            .download(id, "preview")
                            .and_then(|r| save_preview(r, &path))
                        {
                            Ok(p) => result["preview"] = json!(p),
                            Err(_) => eprintln!("预览图未能保存，模型文件已保存"),
                        }
                    }
                    return Ok(result);
                }
                Some("failed" | "cancelled" | "expired") => {
                    bail!("任务失败、取消或过期，请检查 API Console · {rid}")
                }
                _ => bail!("未知任务状态 · {rid}"),
            }
        }
    }
}

fn output_temp(dir: &Path) -> Result<NamedTempFile> {
    fs::create_dir_all(dir)?;
    Ok(tempfile::Builder::new()
        .prefix("tripo-")
        .suffix(".part")
        .tempfile_in(dir)?)
}

fn save_model(mut src: impl Read, mut file: NamedTempFile) -> Result<PathBuf> {
    let mut header = [0u8; 27];
    src.read_exact(&mut header).context("模型文件不完整")?;
    // 按文件内容选择扩展名。多文件压缩包原样保存，不自动解压。
    let ext = if header.starts_with(b"glTF\x02\0\0\0") && &header[16..20] == b"JSON" {
        "glb"
    } else if header.starts_with(b"Kaydara FBX Binary  \0\x1a\0") || header.starts_with(b"; FBX ") {
        "fbx"
    } else if header.starts_with(b"PK\x03\x04") {
        "zip"
    } else {
        bail!("未收到 GLB、FBX 或 ZIP 模型文件")
    };
    const MAX: u64 = 512 * MIB;
    file.write_all(&header)?;
    let remaining = MAX - header.len() as u64;
    let n = std::io::copy(&mut src.take(remaining + 1), &mut file)?;
    ensure!(n > 0 && n <= remaining, "模型为空或超过 512 MiB");
    if ext == "glb" {
        let expected = u32::from_le_bytes(header[8..12].try_into()?) as u64;
        ensure!(
            expected == n + header.len() as u64,
            "GLB 长度不符，请续查下载"
        );
    }
    file.flush()?;
    let dest = file.path().with_extension(ext);
    file.persist_noclobber(&dest).map_err(|e| e.error)?;
    Ok(std::path::absolute(dest)?)
}

fn save_preview(src: impl Read, model: &Path) -> Result<PathBuf> {
    let mut bytes = Vec::new();
    src.take(20 * MIB + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 20 * MIB as usize, "预览图过大");
    let (format, _, _) = validate_image(&bytes)?;
    let dest = model.with_extension(format.extensions_str()[0]);
    let mut temp = NamedTempFile::new_in(model.parent().context("缺少输出目录")?)?;
    temp.write_all(&bytes)?;
    temp.persist_noclobber(&dest).map_err(|e| e.error)?;
    Ok(dest)
}

pub fn run(cmd: &Command, client: &Client, token: &str) -> Result<Value> {
    let gateway = Gateway {
        client,
        token,
        v1: account::API,
        v3: account::TRIPO_API,
    };
    let (id, temp) = match cmd {
        Command::Resume {
            task_id,
            output_dir,
        } => (task_id.clone(), output_temp(output_dir)?),
        Command::Install => unreachable!(),
        Command::Status | Command::Generate(_) => {
            let (data, rid) = model_catalog(client, token)?;
            let catalog = data["data"].as_array().context("网关未返回模型列表")?;
            let visible = |name: &str| catalog.iter().any(|m| m["id"] == name);
            let upload = visible("tripo-upload");
            if let Command::Generate(args) = cmd {
                let body = options(args)?;
                ensure!(
                    visible(&args.model),
                    "当前令牌不可见 {} · {rid}",
                    args.model
                );
                ensure!(
                    args.image.is_none() || upload,
                    "当前令牌没有 tripo-upload 权限 · {rid}"
                );
                let temp = output_temp(&args.output_dir)?;
                (gateway.submit(args, body)?, temp)
            } else {
                let models: Vec<_> = MODELS.into_iter().filter(|m| visible(m)).collect();
                ensure!(!models.is_empty(), "当前令牌没有 Tripo 模型权限 · {rid}");
                return Ok(json!({"models":models,"upload":upload,"request_id":rid}));
            }
        }
    };
    eprintln!("Tripo 任务 {id} · 中断后用 model resume --task-id {id} 续查");
    gateway
        .wait(&id, temp)
        .with_context(|| format!("任务 {id}，请勿重复提交"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    fn parse(args: &[&str]) -> Result<Generate> {
        let input = ["app", "model", "generate"]
            .into_iter()
            .chain(args.iter().copied());
        let Action::Model(Command::Generate(args)) = Cli::try_parse_from(input)?.action else {
            unreachable!()
        };
        Ok(args)
    }

    #[test]
    fn validate_source_and_cost_options_before_upload() {
        let args = parse(&["--prompt", "陶罐", "--no-texture"]).unwrap();
        assert_eq!(
            options(&args).unwrap(),
            json!({"model":"tripo-h3.1","prompt":"陶罐","texture":false,"pbr":false})
        );
        for invalid in [
            vec![],
            vec!["--back", "other.png"],
            vec!["--prompt", "text", "--front", "x.png"],
            vec!["--prompt", "text", "--left", "x.png"],
            vec![
                "--image",
                "x.png",
                "--no-texture",
                "--texture-quality",
                "detailed",
            ],
            vec!["--prompt", "text", "--model", "tripo-p1", "--quad"],
            vec![
                "--prompt",
                "text",
                "--model",
                "tripo-p2",
                "--quad",
                "--face-limit",
                "25001",
            ],
            vec![
                "--prompt",
                "text",
                "--model",
                "tripo-p2",
                "--geometry-quality",
                "detailed",
            ],
            vec!["--prompt", "text", "--model", "tripo-h3.5", "--quad"],
            vec!["--prompt", "text", "--model", "tripo-upload"],
        ] {
            assert!(
                parse(&invalid).and_then(|args| options(&args)).is_err(),
                "{invalid:?}"
            );
        }
        for invalid in ["task_", "task_../tripo", "task_abc?key=xyz", "file_foreign"] {
            assert!(public_id(invalid).is_err());
        }
    }

    fn glb() -> Vec<u8> {
        let json = br#"{"asset":{"version":"2.0"}} "#;
        let mut buf = b"glTF\x02\0\0\0".to_vec();
        buf.extend_from_slice(&(20 + json.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(json.len() as u32).to_le_bytes());
        buf.extend_from_slice(b"JSON");
        buf.extend_from_slice(json);
        buf
    }

    #[test]
    fn validate_download_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = || output_temp(dir.path()).unwrap();
        assert!(save_model(&glb()[..31], tmp()).is_err());
        assert!(save_model(&b"<html>not a 3D model or artifact</html>"[..], tmp()).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        let file = tmp();
        let dest = file.path().with_extension("glb");
        fs::write(&dest, "prior").unwrap();
        assert!(save_model(glb().as_slice(), file).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"prior");
        let binary = b"Kaydara FBX Binary  \0\x1a\0\x1c\x1d\0\0fixture";
        assert_eq!(
            save_model(&binary[..], tmp()).unwrap().extension().unwrap(),
            "fbx"
        );
    }

    #[test]
    fn views_use_owned_uploads_then_fetch_artifacts_through_the_gateway() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("private.png");
        image::DynamicImage::new_rgb8(2, 2).save(&input).unwrap();
        let png = fs::read(&input).unwrap();
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let id = "task_0123456789abcdefghijklmnopqrstuv";
        let front = "task_11111111111111111111111111111111";
        let back = "task_22222222222222222222222222222222";
        let worker = std::thread::spawn(move || {
            let envelope = |data: Value| json!({"code":0,"data":data}).to_string().into_bytes();
            let expected = [
                (
                    "POST /v3/files".to_string(),
                    envelope(json!({"file_token":front})),
                ),
                (
                    "POST /v3/files".to_string(),
                    envelope(json!({"file_token":back})),
                ),
                (
                    "POST /v3/generation/multiview-to-model".to_string(),
                    envelope(json!({"task_id":id})),
                ),
                (
                    format!("GET /v3/tasks/{id}"),
                    envelope(
                        json!({"task_id":id,"status":"success","credits_consumed":110,
                  "output":{"model_url":"https://example.invalid/private","rendered_image_url":"https://example.invalid/preview"}}),
                    ),
                ),
                (format!("GET /v1/tasks/{id}/artifacts/model/content"), glb()),
                (format!("GET /v1/tasks/{id}/artifacts/preview/content"), png),
            ];
            for (route, response) in expected {
                let (mut stream, _) = server.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line.trim(), format!("{route} HTTP/1.1"));
                let mut length = 0;
                let mut authorized = false;
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((key, value)) = line.split_once(':') {
                        if key.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap();
                        }
                        if key.eq_ignore_ascii_case("authorization") {
                            authorized = value.trim() == "Bearer fixture";
                        }
                    }
                }
                assert!(authorized);
                let mut body = vec![0u8; length];
                reader.read_exact(&mut body).unwrap();
                if route.ends_with("/files") {
                    let text = String::from_utf8_lossy(&body);
                    assert!(text.contains("name=\"file\"; filename=\"input.png\""));
                    assert!(!text.contains("private.png"));
                } else if route.starts_with("POST") {
                    assert_eq!(
                        serde_json::from_slice::<Value>(&body).unwrap(),
                        json!({"model":"tripo-p2","quad":true,"pbr":true,"texture":true,"inputs":[{"front":front},{"back":back}]})
                    );
                }
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    response.len()
                )
                .unwrap();
                stream.write_all(&response).unwrap();
            }
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(6))
            .build()
            .unwrap();
        let gateway = Gateway {
            client: &client,
            token: "fixture",
            v1: &format!("{base}/v1"),
            v3: &format!("{base}/v3"),
        };
        let path = input.to_str().unwrap();
        let args = parse(&[
            "--front", path, "--back", path, "--model", "tripo-p2", "--quad",
        ])
        .unwrap();
        let submitted = gateway.submit(&args, options(&args).unwrap()).unwrap();
        assert_eq!(submitted, id);
        let result = gateway.wait(id, output_temp(dir.path()).unwrap()).unwrap();
        worker.join().unwrap();
        assert_eq!(fs::read(result["path"].as_str().unwrap()).unwrap(), glb());
        assert_eq!(
            fs::read(result["preview"].as_str().unwrap()).unwrap(),
            fs::read(input).unwrap()
        );
        assert_eq!(result["credits"], 110.0);
        assert!(!result.to_string().contains("example.invalid"));
    }
}
