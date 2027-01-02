use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tributary_control::chain::{PrepayIntent, RefundIntent};

use crate::config::ServiceConfig;
use crate::door::{verify_wallet_signature, DoorError, SolanaDoor};

const MAX_REQUEST_BYTES: usize = 64 * 1024;

pub async fn serve(config: ServiceConfig) -> Result<(), DoorError> {
    let listener = TcpListener::bind(("127.0.0.1", config.port))
        .await
        .map_err(|_| DoorError::config("ListenFailed"))?;
    let door = config.door;
    let token = Arc::new(config.token);
    loop {
        let (stream, _) = listener
            .accept()
            .await
            .map_err(|_| DoorError::config("AcceptFailed"))?;
        let door = door.clone();
        let token = token.clone();
        tokio::spawn(async move {
            let _ =
                tokio::time::timeout(Duration::from_secs(5), connection(door, token, stream)).await;
        });
    }
}

async fn connection(
    door: Arc<SolanaDoor>,
    token: Arc<String>,
    mut stream: TcpStream,
) -> Result<(), DoorError> {
    let request = read_request(&mut stream).await?;
    let response = handle_request(door, &token, request).await;
    write_response(&mut stream, response).await
}

struct Request {
    method: String,
    target: String,
    token: Option<String>,
    content_type: Option<String>,
    body: Vec<u8>,
}

struct Response {
    status: u16,
    body: Value,
}

async fn read_request(stream: &mut TcpStream) -> Result<Request, DoorError> {
    let mut bytes = Vec::new();
    let header_end = loop {
        let mut chunk = [0u8; 4096];
        let read = stream
            .read(&mut chunk)
            .await
            .map_err(|_| DoorError::bad_request("ReadFailed"))?;
        if read == 0 {
            return Err(DoorError::bad_request("TruncatedRequest"));
        }
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(DoorError::bad_request("RequestTooLarge"));
        }
        if let Some(index) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
    };
    let head = std::str::from_utf8(&bytes[..header_end])
        .map_err(|_| DoorError::bad_request("InvalidHeaders"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| DoorError::bad_request("InvalidRequestLine"))?;
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() != 3 || parts[2] != "HTTP/1.1" {
        return Err(DoorError::bad_request("InvalidRequestLine"));
    }
    let mut token = None;
    let mut content_type = None;
    let mut content_length = None;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| DoorError::bad_request("InvalidHeader"))?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("authorization") {
            token = value.strip_prefix("Bearer ").map(str::to_string);
        } else if name.eq_ignore_ascii_case("content-type") {
            content_type = Some(value.to_string());
        } else if name.eq_ignore_ascii_case("content-length") {
            content_length = Some(
                value
                    .parse::<usize>()
                    .map_err(|_| DoorError::bad_request("InvalidContentLength"))?,
            );
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(DoorError::bad_request("UnsupportedTransferEncoding"));
        }
    }
    let body = bytes[header_end..].to_vec();
    if content_length.is_some_and(|length| length != body.len()) {
        return Err(DoorError::bad_request("InvalidContentLength"));
    }
    Ok(Request {
        method: parts[0].to_string(),
        target: parts[1].to_string(),
        token,
        content_type,
        body,
    })
}

async fn handle_request(door: Arc<SolanaDoor>, expected_token: &str, request: Request) -> Response {
    let Some(token) = request.token else {
        return response(401, "Unauthorized");
    };
    if !constant_time_eq(token.as_bytes(), expected_token.as_bytes()) {
        return response(401, "Unauthorized");
    }
    let (path, query) = request
        .target
        .split_once('?')
        .unwrap_or((&request.target, ""));
    match (request.method.as_str(), path) {
        ("GET", "/prepaid") => {
            let Some(renter) = query.strip_prefix("renter=") else {
                return response(400, "MissingRenter");
            };
            match door.read_prepaid(renter).await {
                Ok(Some(record)) => Response {
                    status: 200,
                    body: json!({"amount_micros": record.amount_micros}),
                },
                Ok(None) => Response {
                    status: 200,
                    body: json!({"amount_micros": Value::Null}),
                },
                Err(error) => error_response(error),
            }
        }
        ("POST", "/sign-prepay") => {
            if !json_content(request.content_type.as_deref()) {
                return response(400, "ExpectedJson");
            }
            #[derive(serde::Deserialize)]
            struct PrepayRequest {
                renter: String,
                renter_key: String,
                amount_micros: i64,
            }
            let Ok(request) = serde_json::from_slice::<PrepayRequest>(&request.body) else {
                return response(400, "InvalidJson");
            };
            let intent = PrepayIntent {
                renter: request.renter,
                renter_key: request.renter_key,
                amount_micros: request.amount_micros,
            };
            match door.sign_prepay(&intent).await {
                Ok(signed) => Response {
                    status: 200,
                    body: json!({"transaction": signed.transaction, "backend_signature": signed.signature}),
                },
                Err(error) => error_response(error),
            }
        }
        ("POST", "/refund") => {
            if !json_content(request.content_type.as_deref()) {
                return response(400, "ExpectedJson");
            }
            #[derive(serde::Deserialize)]
            struct RefundRequest {
                renter: String,
                destination: String,
                amount_micros: i64,
            }
            let Ok(request) = serde_json::from_slice::<RefundRequest>(&request.body) else {
                return response(400, "InvalidJson");
            };
            let intent = RefundIntent {
                renter: request.renter,
                destination: request.destination,
                amount_micros: request.amount_micros,
            };
            match door.send_refund(&intent).await {
                Ok(signature) => Response {
                    status: 200,
                    body: json!({"signature": signature}),
                },
                Err(error) => error_response(error),
            }
        }
        ("POST", "/verify-signature") => {
            #[derive(serde::Deserialize)]
            struct VerifyRequest {
                wallet: String,
                message: String,
                signature: String,
            }
            if !json_content(request.content_type.as_deref()) {
                return response(400, "ExpectedJson");
            }
            let Ok(request) = serde_json::from_slice::<VerifyRequest>(&request.body) else {
                return response(400, "InvalidJson");
            };
            Response {
                status: 200,
                body: json!({"valid": verify_wallet_signature(&request.wallet, &request.message, &request.signature)}),
            }
        }
        _ => response(404, "NotFound"),
    }
}

fn json_content(content_type: Option<&str>) -> bool {
    content_type.is_some_and(|value| value.starts_with("application/json"))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

fn response(status: u16, error: &str) -> Response {
    Response {
        status,
        body: json!({"error": error}),
    }
}

fn error_response(error: DoorError) -> Response {
    Response {
        status: error.status,
        body: json!({"error": error.name}),
    }
}

async fn write_response(stream: &mut TcpStream, response: Response) -> Result<(), DoorError> {
    let body = response.body.to_string();
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "Error",
    };
    let headers = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.status,
        reason,
        body.len()
    );
    stream
        .write_all(headers.as_bytes())
        .await
        .map_err(|_| DoorError::bad_request("WriteFailed"))?;
    stream
        .write_all(body.as_bytes())
        .await
        .map_err(|_| DoorError::bad_request("WriteFailed"))?;
    stream
        .shutdown()
        .await
        .map_err(|_| DoorError::bad_request("WriteFailed"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use solana_client::nonblocking::rpc_client::RpcClient;
    use solana_sdk::pubkey::Pubkey;
    use solana_sdk::signature::{Keypair, Signer};

    fn door() -> Arc<SolanaDoor> {
        Arc::new(SolanaDoor::new(
            RpcClient::new("http://127.0.0.1:1".into()),
            Pubkey::new_unique(),
            Pubkey::new_unique(),
            Arc::new(Keypair::new()),
        ))
    }

    fn request(method: &str, target: &str, token: &str, body: Value) -> Request {
        Request {
            method: method.into(),
            target: target.into(),
            token: Some(token.into()),
            content_type: Some("application/json".into()),
            body: body.to_string().into_bytes(),
        }
    }

    #[tokio::test]
    async fn bearer_auth_is_required() {
        let response = handle_request(
            door(),
            "secret",
            request("GET", "/prepaid?renter=x", "wrong", Value::Null),
        )
        .await;
        assert_eq!(response.status, 401);
        assert_eq!(response.body, json!({"error": "Unauthorized"}));
    }

    #[tokio::test]
    async fn signature_route_returns_true_and_false_not_errors() {
        let wallet = Keypair::new();
        let message = "challenge";
        let signature = wallet.sign_message(message.as_bytes()).to_string();
        let mut body = json!({"wallet": wallet.pubkey().to_string(), "message": message, "signature": signature});
        let response = handle_request(
            door(),
            "secret",
            request("POST", "/verify-signature", "secret", body.clone()),
        )
        .await;
        assert_eq!(response.status, 200);
        assert_eq!(response.body, json!({"valid": true}));
        body["signature"] = Value::String("bad".into());
        let response = handle_request(
            door(),
            "secret",
            request("POST", "/verify-signature", "secret", body),
        )
        .await;
        assert_eq!(response.status, 200);
        assert_eq!(response.body, json!({"valid": false}));
    }
}
