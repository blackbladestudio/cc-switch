use super::*;

const VIDEO_MODEL: &str = "doubao-seedance-2-0-260128";
const TASKS: &str = "contents/generations/tasks";

#[derive(Subcommand)]
pub enum Command {
    /// 仅检查视频模型权限
    Status,
    /// 提交一次任务，等待并保存 MP4
    Generate {
        #[arg(long)]
        prompt: String,
        #[arg(long)]
        first_frame: Option<PathBuf>,
        #[arg(long, default_value = "720p", value_parser = ["480p", "720p", "1080p", "4k"])]
        resolution: String,
        #[arg(long, default_value = "16:9", value_parser = ["16:9","9:16","1:1","4:3","3:4","21:9","adaptive"])]
        ratio: String,
        #[arg(long, default_value_t=5, value_parser=clap::value_parser!(u8).range(4..=15))]
        duration: u8,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// 仅查询并保存原任务，不重新生成
    Resume {
        #[arg(long, value_parser = task_id)]
        task_id: String,
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

fn task_id(s: &str) -> Result<String, String> {
    if s.starts_with("task_")
        && (6..=191).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        Ok(s.to_owned())
    } else {
        Err("请输入 API Console 返回的 task_ 开头的任务编号".into())
    }
}

fn body(
    prompt: &str,
    frame: Option<&Path>,
    resolution: &str,
    ratio: &str,
    duration: u8,
) -> Result<Value> {
    ensure!(!prompt.trim().is_empty(), "提示词不能为空");
    let mut content = vec![json!({"type":"text","text":prompt})];
    if let Some(path) = frame {
        ensure!(path.is_file(), "首帧必须是本地图片文件");
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(10 * MIB + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= (10 * MIB) as usize,
            "首帧图片请压缩至 10 MiB 以内"
        );
        let (fmt, _, _) = validate_image(&bytes)?;
        let url = format!(
            "data:{};base64,{}",
            fmt.to_mime_type(),
            STANDARD.encode(bytes)
        );
        content.push(json!({"type":"image_url","role":"first_frame","image_url":{"url":url}}));
    }
    Ok(
        json!({"model":VIDEO_MODEL,"content":content,"resolution":resolution,"ratio":ratio,"duration":duration,"generate_audio":false}),
    )
}

fn output_file(output: Option<&Path>) -> Result<NamedTempFile> {
    let dir = if let Some(path) = output {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("mp4")),
            "输出文件须为 .mp4"
        );
        ensure!(!path.try_exists()?, "目标文件已存在，请指定新路径");
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    } else {
        Path::new("output/seedance")
    };
    fs::create_dir_all(dir)?;
    Ok(tempfile::Builder::new()
        .prefix("seedance-")
        .tempfile_in(dir)?)
}

fn save(
    mut response: impl Read,
    mut temp: NamedTempFile,
    output: Option<&Path>,
) -> Result<PathBuf> {
    let mut head = [0u8; 12];
    response.read_exact(&mut head)?;
    ensure!(&head[4..8] == b"ftyp", "未收到有效 MP4");
    temp.write_all(&head)?;
    let size = std::io::copy(&mut response.take(512 * MIB + 1), &mut temp)?;
    ensure!(size > 0 && size <= 512 * MIB, "视频为空或超过下载限制");
    temp.flush()?;
    let path = output
        .map(Path::to_owned)
        .unwrap_or_else(|| temp.path().with_extension("mp4"));
    temp.persist_noclobber(&path).map_err(|e| e.error)?;
    Ok(std::path::absolute(path)?)
}

fn wait_for_video(
    client: &Client,
    token: &str,
    id: &str,
    temp: NamedTempFile,
    output: Option<&Path>,
) -> Result<Value> {
    let started = Instant::now();
    loop {
        ensure!(started.elapsed() < Duration::from_secs(1200), "等待超时");
        let req = client
            .get(format!("{}/{TASKS}/{id}", account::API))
            .timeout(Duration::from_secs(30));
        let (data, request_id) = request(req, token)?;
        match data["status"].as_str() {
            Some("queued" | "running") => std::thread::sleep(Duration::from_secs(8)),
            Some("succeeded") => {
                let response = client
                    .get(format!(
                        "{}/tasks/{id}/artifacts/video/content",
                        account::API
                    ))
                    .bearer_auth(token)
                    .send()?;
                ensure!(
                    response.status() == StatusCode::OK,
                    "视频下载失败 HTTP {}",
                    response.status()
                );
                let path = save(response, temp, output)?;
                return Ok(
                    json!({"path":path,"task_id":id,"model":VIDEO_MODEL,"tokens":data.pointer("/usage/total_tokens"),"request_id":request_id}),
                );
            }
            Some("failed" | "cancelled" | "expired") => {
                bail!("任务已失败或过期，请在 API Console 查看详情 · {request_id}")
            }
            _ => bail!("任务状态异常 · {request_id}"),
        }
    }
}

pub fn run(cmd: &Command, client: &Client, token: &str) -> Result<Value> {
    let (id, temp, output) = match cmd {
        Command::Status => return check_model(client, token, VIDEO_MODEL),
        Command::Resume { task_id, output } => {
            (task_id.clone(), output_file(output.as_deref())?, output)
        }
        Command::Generate {
            prompt,
            first_frame,
            resolution,
            ratio,
            duration,
            output,
        } => {
            let payload = body(prompt, first_frame.as_deref(), resolution, ratio, *duration)?;
            let temp = output_file(output.as_deref())?;
            let req = client
                .post(format!("{}/{TASKS}", account::API))
                .json(&payload)
                .timeout(Duration::from_secs(90));
            let (data, rid) =
                request(req, token).context("提交结果不确定时请先核查任务记录，勿重复提交")?;
            let id = task_id(data["id"].as_str().unwrap_or_default())
                .map_err(|_| anyhow::anyhow!("网关未返回有效任务编号，请核查记录 · {rid}"))?;
            (id, temp, output)
        }
    };
    eprintln!("Seedance 任务 {id} · 中断后用 video resume --task-id {id} 续查");
    wait_for_video(client, token, &id, temp, output.as_deref())
        .with_context(|| format!("任务 {id}，请勿重复提交"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid_defaults_and_restricted_resume() {
        let cli = Cli::try_parse_from(["app", "video", "generate", "--prompt", "海岸"]).unwrap();
        let Action::Video(Command::Generate {
            prompt,
            resolution,
            duration,
            ratio,
            ..
        }) = cli.action
        else {
            panic!()
        };
        let data = body(&prompt, None, &resolution, &ratio, duration).unwrap();
        assert_eq!(
            data,
            json!({"model":VIDEO_MODEL,"content":[{"type":"text","text":"海岸"}],"resolution":"720p","ratio":"16:9","duration":5,"generate_audio":false})
        );
        assert!(Cli::try_parse_from([
            "app",
            "video",
            "generate",
            "--prompt",
            "x",
            "--duration",
            "16"
        ])
        .is_err());
        assert!(task_id("task_abc-1").is_ok());
        for bad in ["task_", "task_../x", "task_x?auth=1", "cgt-123"] {
            assert!(task_id(bad).is_err())
        }
    }
    #[test]
    fn first_frame_is_explicit_and_validated() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("private.png");
        image::DynamicImage::new_rgb8(2, 2).save(&file).unwrap();
        let data = body("海岸", Some(&file), "480p", "16:9", 4).unwrap();
        assert_eq!(data["content"][1]["role"], "first_frame");
        assert!(data["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert!(!data.to_string().contains("private.png"));
        fs::write(&file, b"not a picture").unwrap();
        assert!(body("海岸", Some(&file), "480p", "16:9", 4).is_err());
    }
    #[test]
    fn download_fails_closed_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("片.mp4");
        let out = Some(path.as_path());
        let mp4 = &b"\x00\x00\x00\x18ftypisomvideo"[..];
        assert!(save(&b"invalid response"[..], output_file(out).unwrap(), out).is_err());
        assert!(!path.exists());
        assert_eq!(save(mp4, output_file(out).unwrap(), out).unwrap(), path);
        assert!(output_file(out).is_err());
        assert_eq!(fs::read(path).unwrap(), mp4);
    }
}
