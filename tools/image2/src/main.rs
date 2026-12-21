mod account;
#[allow(dead_code)]
mod install;
mod modelgen;
#[cfg(test)]
mod tests;
mod video;

use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use clap::{Args, Parser, Subcommand};
use image::{ImageFormat, ImageReader};
use reqwest::{
    blocking::{multipart, Client, RequestBuilder},
    redirect, StatusCode,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const MODEL: &str = "gpt-image-2";
const MIB: u64 = 1024 * 1024;

#[derive(Parser)]
#[command(
    version,
    about = "BlackBlade ImageGen / VideoGen / ModelGen · CC Switch"
)]
struct Cli {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// 使用工作室 Tripo 3D 模型任务
    #[command(subcommand)]
    Model(modelgen::Command),
    /// 使用工作室 Seedance 视频任务
    #[command(subcommand)]
    Video(video::Command),
    /// 检查当前团队令牌能否看到 Image2，不会生成图片
    Status,
    /// 从文字生成一张 PNG
    Generate(Drawing),
    /// 用给定的本地 PNG/JPEG/WebP 编辑一张图片
    Edit {
        #[arg(long)]
        input: PathBuf,
        #[command(flatten)]
        drawing: Drawing,
    },
    /// 为当前用户安装或更新 $image2 Skill
    Install,
}

#[derive(Args)]
struct Drawing {
    #[arg(long)]
    prompt: String,
    /// 例如 1024x1024、2048x1152 或 auto。编辑默认 auto
    #[arg(long,value_parser=size)]
    size: Option<String>,
    #[arg(long,default_value="medium",value_parser=["low","medium","high","auto"])]
    quality: String,
    /// 新 PNG 文件路径。默认在 output/image2 创建唯一文件
    #[arg(long)]
    output: Option<PathBuf>,
}

fn size(s: &str) -> Result<String, String> {
    if s == "auto" {
        return Ok(s.into());
    }
    let (w, h) = s
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
        .ok_or("尺寸应为 宽x高 或 auto")?;
    if w.max(h) > 3840
        || w % 16 != 0
        || h % 16 != 0
        || w.max(h) > 3 * w.min(h)
        || !(655360..=8294400).contains(&(w * h))
    {
        return Err(
            "宽高需为 16 的倍数，最长边 3840，比例不超过 3:1，总像素在 655360 到 8294400 之间"
                .into(),
        );
    }
    Ok(format!("{w}x{h}"))
}

fn client() -> Result<Client> {
    let builder = Client::builder();
    #[cfg(windows)]
    let builder = {
        // Some Windows app containers don't inherit the machine's domain roots
        // in CurrentUser, the only store consulted by rustls-native-certs.
        use schannel::{cert_context::ValidUses, cert_store::CertStoreBuilder};
        let mut builder = builder;
        if let Ok(roots) = CertStoreBuilder::new()
            .read_only()
            .open_local_machine("ROOT")
        {
            for cert in roots.certs() {
                let server_auth = match cert.valid_uses() {
                    Ok(ValidUses::All) => true,
                    Ok(ValidUses::Oids(ids)) => ids.iter().any(|oid| oid == "1.3.6.1.5.5.7.3.1"),
                    _ => false,
                };
                if server_auth && cert.is_time_valid().unwrap_or(false) {
                    builder = builder
                        .add_root_certificate(reqwest::Certificate::from_der(cert.to_der())?);
                }
            }
        }
        builder
    };
    Ok(builder
        .https_only(true)
        .no_proxy()
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_secs(1200))
        .build()?)
}

fn request(req: RequestBuilder, token: &str) -> Result<(Value, String)> {
    let response = req
        .bearer_auth(token)
        .send()
        .context("网关请求失败，若已提交任务，先确认执行结果再重试")?;
    let id = response
        .headers()
        .get("x-oneapi-request-id")
        .and_then(|s| s.to_str().ok())
        .filter(|s| {
            s.len() <= 100
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
        .unwrap_or("unknown")
        .to_owned();
    let status = response.status();
    if !status.is_success() {
        let message = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "检查团队令牌和分组权限",
            StatusCode::TOO_MANY_REQUESTS => "网关限流或额度不足",
            StatusCode::BAD_REQUEST => "请检查提示词、尺寸、输入文件及模型支持范围",
            _ => "请凭请求 ID 检查网关状态",
        };
        bail!("HTTP {status} · {message} · {id}")
    }
    let mut bytes = Vec::new();
    response
        .take(64 * MIB + 1)
        .read_to_end(&mut bytes)
        .with_context(|| format!("响应中断 · {id}"))?;
    ensure!(bytes.len() <= 64 * MIB as usize, "响应过大 · {id}");
    let data =
        serde_json::from_slice(&bytes).with_context(|| format!("网关未返回有效 JSON · {id}"))?;
    Ok((data, id))
}

fn validate_image(bytes: &[u8]) -> Result<(ImageFormat, u32, u32)> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let format = reader.format().context("无法识别图片格式")?;
    ensure!(
        matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        ),
        "只支持 PNG/JPEG/WebP"
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(256 * MIB);
    reader.limits(limits);
    let img = reader.decode().context("图片解码失败")?;
    Ok((format, img.width(), img.height()))
}

fn build_request(client: &Client, args: &Drawing, input: Option<&Path>) -> Result<RequestBuilder> {
    ensure!(!args.prompt.trim().is_empty(), "提示词不能为空");
    let size = args
        .size
        .as_deref()
        .unwrap_or(if input.is_some() { "auto" } else { "1024x1024" });
    if let Some(input) = input {
        ensure!(input.is_file(), "输入必须是本地图片文件");
        let mut bytes = Vec::new();
        fs::File::open(input)?
            .take(50 * MIB)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() < 50 * MIB as usize, "输入图片必须小于 50 MiB");
        let (format, _, _) = validate_image(&bytes)?;
        let file = multipart::Part::bytes(bytes)
            .file_name(format!("input.{}", format.extensions_str()[0]))
            .mime_str(format.to_mime_type())?;
        let form = multipart::Form::new()
            .text("model", MODEL)
            .text("prompt", args.prompt.clone())
            .text("size", size.to_owned())
            .text("quality", args.quality.clone())
            .text("n", "1")
            .part("image", file);
        Ok(client
            .post(format!("{}/images/edits", account::API))
            .multipart(form))
    } else {
        Ok(client
            .post(format!("{}/images/generations", account::API))
            .json(&json!({
                "model":MODEL,"prompt":args.prompt,"size":size,"quality":args.quality,"n":1
            })))
    }
}

fn output_temp(output: Option<&Path>) -> Result<NamedTempFile> {
    let dir = if let Some(path) = output {
        ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("png")),
            "输出文件扩展名须为 .png"
        );
        ensure!(!path.try_exists()?, "目标文件已存在，请指定新路径");
        path.parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    } else {
        Path::new("output/image2")
    };
    fs::create_dir_all(dir)?;
    Ok(tempfile::Builder::new()
        .prefix("image2-")
        .suffix(".tmp")
        .tempfile_in(dir)?)
}

fn save(data: &Value, mut temp: NamedTempFile, output: Option<&Path>) -> Result<Value> {
    let encoded = data
        .pointer("/data/0/b64_json")
        .and_then(Value::as_str)
        .context("响应缺少 b64_json")?;
    let bytes = STANDARD.decode(encoded)?;
    let (fmt, w, h) = validate_image(&bytes)?;
    ensure!(fmt == ImageFormat::Png, "返回格式不是 PNG");
    temp.write_all(&bytes)?;
    temp.flush()?;
    let mut path = output
        .map(Path::to_owned)
        .unwrap_or_else(|| temp.path().with_extension("png"));
    if let Err(err) = temp.persist_noclobber(&path) {
        // A concurrent writer may have created the requested name during generation.
        if err.error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(err.error.into());
        }
        path = err.file.path().with_extension("png");
        err.file.persist_noclobber(&path)?;
        eprintln!("文件名已被占用，改用唯一文件名");
    }
    Ok(json!({"path":std::path::absolute(path)?,"width":w,"height":h}))
}

fn model_catalog(client: &Client, token: &str) -> Result<(Value, String)> {
    let req = client
        .get(format!("{}/models", account::API))
        .timeout(Duration::from_secs(15));
    request(req, token)
}

fn check_model(client: &Client, token: &str, model: &str) -> Result<Value> {
    let (data, id) = model_catalog(client, token)?;
    ensure!(
        data["data"]
            .as_array()
            .is_some_and(|a| a.iter().any(|m| m["id"] == model)),
        "当前团队令牌不可见 {model} · {id}"
    );
    Ok(json!({"model":model,"available":true,"gateway":account::API,"request_id":id}))
}

fn run() -> Result<Value> {
    let action = Cli::parse().action;
    let home = dirs::home_dir()
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .filter(|path| path.is_absolute())
        .context("找不到用户目录")?;
    if matches!(
        action,
        Action::Install | Action::Model(modelgen::Command::Install)
    ) {
        let exe = fs::read(std::env::current_exe()?)?;
        let path = if matches!(action, Action::Install) {
            install::install(&home, &exe)?
        } else {
            install::MODELGEN.install_at(home.join(".agents/skills/modelgen"), &exe)?
        };
        return Ok(json!({"skill":path}));
    }
    let token = account::token(&home)?;
    let client = client()?;
    let (args, input) = match &action {
        Action::Model(command) => return modelgen::run(command, &client, &token),
        Action::Video(command) => return video::run(command, &client, &token),
        Action::Status => return check_model(&client, &token, MODEL),
        Action::Generate(args) => (args, None),
        Action::Edit { input, drawing } => (drawing, Some(input.as_path())),
        Action::Install => unreachable!(),
    };
    let req = build_request(&client, args, input)?;
    let output = args.output.as_deref();
    let temp = output_temp(output)?;
    let start = Instant::now();
    let (data, id) = request(req, &token)?;
    let mut result =
        save(&data, temp, output).with_context(|| format!("保存失败，勿直接重复提交 · {id}"))?;
    result["request_id"] = json!(id);
    result["model"] = json!(MODEL);
    result["elapsed_ms"] = json!(start.elapsed().as_millis());
    Ok(result)
}

fn main() {
    match run() {
        Ok(value) => println!("{value}"),
        Err(err) => {
            eprintln!("BlackBlade: {err:#}");
            std::process::exit(1);
        }
    }
}
