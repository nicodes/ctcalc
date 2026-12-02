use clap::{Args, Parser, Subcommand, ValueEnum};
use reqwest::Url;
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::error::Error;
use std::io::Read;
use std::process::ExitCode;
use std::time::Duration;

const API: &str = "https://app.ctcalc.com/api";
const MAX_REPLY_BYTES: usize = 64 * 1024;
const VERSION: &str = concat!(env!("CTCALC_VERSION"), " (", env!("CTCALC_REVISION"), ")");

#[derive(Parser)]
#[command(version = VERSION, about = "Look up an EPA table CT value with CT Calc")]
struct Cli {
    #[arg(long, global = true, env = "CTCALC_API_URL", default_value = API)]
    api: Url,
    /// Write the versioned API response as JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List disinfectants, organisms and supported inactivation levels.
    Options,
    /// Calculate CT in mg·min/L for one set of conditions.
    Calculate(Calculation),
}

#[derive(Clone, Copy, Serialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
#[value(rename_all = "snake_case")]
enum Disinfectant {
    FreeChlorine,
    ChlorineDioxide,
    Chloramine,
    Ozone,
}

#[derive(Clone, Copy, Serialize, ValueEnum)]
#[serde(rename_all = "snake_case")]
enum Pathogen {
    Giardia,
    Virus,
}

fn finite_number(input: &str) -> Result<f64, String> {
    let value: f64 = input.parse().map_err(|_| "expected a number".to_owned())?;
    if !value.is_finite() {
        return Err("expected a finite number".to_owned());
    }
    Ok(value)
}

#[derive(Args, Serialize)]
#[serde(rename_all = "camelCase")]
struct Calculation {
    #[arg(long, value_enum)]
    disinfectant: Disinfectant,
    #[arg(long, value_enum)]
    pathogen: Pathogen,
    /// Water temperature in °C.
    #[arg(long, value_parser = finite_number, allow_negative_numbers = true)]
    temperature: f64,
    /// Desired log reduction.
    #[arg(long = "log", value_parser = finite_number)]
    inactivation_log: f64,
    /// Disinfectant residual in mg/L, required for free chlorine and Giardia.
    #[arg(long = "residual", value_parser = finite_number)]
    #[serde(skip_serializing_if = "Option::is_none")]
    concentration: Option<f64>,
    /// pH, required for free chlorine and Giardia.
    #[arg(long, value_parser = finite_number)]
    #[serde(skip_serializing_if = "Option::is_none")]
    ph: Option<f64>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    v: u32,
    ok: bool,
    result: Option<T>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
    field: Option<String>,
}

#[derive(Deserialize)]
struct Reading {
    unit: String,
    rounded: f64,
    interpolated: f64,
    formula: Option<f64>,
}

#[derive(Deserialize)]
struct Options {
    pairs: Vec<Pair>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pair {
    disinfectant: String,
    pathogen: String,
    inactivation_logs: Vec<f64>,
    requires_water_chemistry: bool,
}

fn endpoint(base: &Url, route: &str) -> Result<Url, Box<dyn Error>> {
    let loopback = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(base.scheme() == "https" || base.scheme() == "http" && loopback)
        || base.host_str().is_none()
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err("--api requires an HTTPS base URL or a loopback HTTP URL".into());
    }
    let mut url = base.clone();
    url.path_segments_mut()
        .map_err(|_| "invalid API base URL")?
        .pop_if_empty()
        .extend(["v1", route]);
    Ok(url)
}

fn response_body(response: Response) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut body = Vec::new();
    response
        .take(MAX_REPLY_BYTES as u64 + 1)
        .read_to_end(&mut body)?;
    if body.len() > MAX_REPLY_BYTES {
        return Err("CT Calc API response exceeded 64 KiB".into());
    }
    Ok(body)
}

fn request<T: DeserializeOwned>(
    request: RequestBuilder,
    json: bool,
    render: impl FnOnce(T),
) -> Result<ExitCode, Box<dyn Error>> {
    let response = request
        .send()
        .map_err(|error| format!("Could not reach CT Calc API: {}", error.without_url()))?;
    let status = response.status();
    let body = response_body(response)?;
    let reply: Envelope<T> = serde_json::from_slice(&body)
        .map_err(|_| format!("CT Calc API returned an invalid response (HTTP {status})"))?;
    if reply.v != 1 {
        return Err(format!("Unsupported CT Calc API response version {}", reply.v).into());
    }
    match (status.is_success(), reply.ok, reply.result, reply.error) {
        (true, true, Some(result), None) => {
            if json {
                println!("{}", std::str::from_utf8(&body)?.trim());
            } else {
                render(result);
            }
            Ok(ExitCode::SUCCESS)
        }
        (false, false, None, Some(error)) => {
            if json {
                println!("{}", std::str::from_utf8(&body)?.trim());
            } else {
                let field = match error.field.as_deref() {
                    Some("concentration") => "residual",
                    Some("inactivationLog") => "log",
                    Some(field) => field,
                    None => "input",
                };
                eprintln!("CT Calc API rejected {field}: {}", error.message);
            }
            Ok(ExitCode::FAILURE)
        }
        _ => Err(format!("CT Calc API returned an inconsistent response (HTTP {status})").into()),
    }
}

fn run(cli: Cli) -> Result<ExitCode, Box<dyn Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = Client::builder()
        .user_agent("ctcalc-cli")
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()?;
    match cli.command {
        Command::Options => request::<Options>(
            client.get(endpoint(&cli.api, "options")?),
            cli.json,
            |options| {
                for pair in options.pairs {
                    let logs: Vec<_> = pair.inactivation_logs.iter().map(f64::to_string).collect();
                    let chemistry = if pair.requires_water_chemistry {
                        " (residual and pH required)"
                    } else {
                        ""
                    };
                    println!(
                        "{} / {}: {} log{}",
                        pair.disinfectant,
                        pair.pathogen,
                        logs.join(", "),
                        chemistry
                    );
                }
            },
        ),
        Command::Calculate(calculation) => request::<Reading>(
            client
                .post(endpoint(&cli.api, "calculate")?)
                .json(&calculation),
            cli.json,
            |reading| {
                println!("Rounded CT       {} {}", reading.rounded, reading.unit);
                println!("Interpolated CT  {} {}", reading.interpolated, reading.unit);
                if let Some(formula) = reading.formula {
                    println!("Regression CT    {formula:.3} {}", reading.unit);
                }
            },
        ),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("ctcalc: {error}");
            ExitCode::FAILURE
        }
    }
}
