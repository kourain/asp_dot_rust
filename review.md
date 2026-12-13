# Báo cáo kiểm tra chuyên sâu ASP.RS - nhánh dev

## 1. Phiên bản mã nguồn được kiểm tra

| Thông tin | Giá trị |
|---|---|
| Repository | [kourain/asp_dot_rust](https://github.com/kourain/asp_dot_rust) |
| Branch | `dev` |
| HEAD | [`8bceaebad9ca4d13e387d3c3130fa04e614fd64f`](https://github.com/kourain/asp_dot_rust/commit/8bceaebad9ca4d13e387d3c3130fa04e614fd64f) |
| Cập nhật cuối | 08/12/2026 |
| Pull request | #69 |
| Nội dung | HttpContext rename from Ref |
| Phương pháp | Static code review |

Mã nguồn được đọc thông qua kết nối GitHub theo đúng commit SHA. Chưa thực hiện `git pull origin dev` trực tiếp hoặc chạy bộ kiểm thử runtime trong đợt kiểm tra này.

## 2. Tổng hợp phát hiện

| ID | Vấn đề | Mức độ |
|---|---|---|
| 01 | HttpContext unsoundness | P0 - Critical |
| 02 | Basic Auth không xác thực credentials | P0 - Critical (có điều kiện) |
| 03 | JWT default secret | P1 - High |
| 04 | Memory cache deadlock | P1 - High |
| 05 | TLS handshake không timeout | P1 - High |
| 06 | Static file có nguy cơ gây cạn RAM | P1 - High |
| 07 | Thiếu feature dependency | P1 - High |
| 08 | BufferStream read_exact sai | P1 - High |
| 09 | Configuration path trên Linux | P1 - High |
| 10 | Configuration reload sai precedence | P2 - Medium |
| 11 | Panic response giữ header cũ | P2 - Medium |
| 12 | WebSocket false timeout | P2 - Medium |
| 13 | Background service lifecycle | P2 - Medium |
| 14 | CORS wildcard credentials | P1 - High (phụ thuộc cấu hình) |
| 15 | Body limit trả sai status | P2 - Medium |

**Tổng cộng: 15 phát hiện, gồm 2 Critical, 8 High và 5 Medium.** Phân loại dựa trên mức độ ảnh hưởng tiềm ẩn, bao gồm lỗi phụ thuộc cấu hình và điều kiện runtime.

## 3. Chi tiết các phát hiện

### Bug 01. HttpContext có thể gây Undefined Behavior

**Mức độ: Critical - P0**

Vị trí:

- [src/utils/unsafe_arc_mut.rs:11-38](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/utils/unsafe_arc_mut.rs#L11-L38)
- [src/http_context/mod.rs:39-58](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/http_context/mod.rs#L39-L58)

Đây là lỗi nghiêm trọng nhất trong phần mã nguồn đã kiểm tra.

```rust
pub(crate) struct UnsafeArcMut<T>(Arc<Shared<T>>);

struct Shared<T>(UnsafeCell<T>);

unsafe impl<T: Send + Sync> Sync for Shared<T> {}
unsafe impl<T: Send + Sync> Send for Shared<T> {}
```

`UnsafeArcMut` triển khai cả `Clone`, `Deref` và `DerefMut`:

```rust
impl<T> DerefMut for UnsafeArcMut<T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.as_ref().0.get() }
    }
}
```

`HttpContext` công khai các khả năng này, cho phép safe Rust tạo nhiều mutable reference đến cùng vùng nhớ.

Ví dụ tái hiện về mặt mã nguồn (chưa chạy Miri):

```rust
fn alias_context(ctx: &mut HttpContext) {
    let mut cloned = ctx.clone();

    let first = &mut ctx.response.body;
    let second = &mut cloned.response.body;

    first.push(1);
    second.push(2);
    first.push(3);
}
```

Hậu quả tiềm ẩn:

- Data race khi các bản clone được sử dụng trong nhiều Tokio task.
- Use-after-free khi một bản clone thay đổi hoặc giải phóng dữ liệu mà bản khác đang tham chiếu.
- Hỏng dữ liệu trong `Vec`, `HashMap`, request hoặc response.
- Undefined Behavior ngay cả khi chỉ sử dụng một thread.
- Các lỗi ngẫu nhiên khi biên dịch ở chế độ release.

**Đề xuất:** Không duy trì đồng thời API `Clone` và `DerefMut` không được đồng bộ hóa. Ưu tiên mô hình `&mut HttpContext` có một chủ sở hữu, hoặc tách context thành các thành phần chia sẻ có cơ chế đồng bộ rõ ràng. Chỉ bỏ `Sync` hoặc thêm comment yêu cầu lập trình viên tự kiểm soát truy cập là chưa đủ.

### Bug 02. Basic Authentication không xác thực username/password

**Mức độ: Critical - P0 nếu dùng để bảo vệ endpoint**

Vị trí: [src/middleware/authorize/basic.rs:25-58](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/middleware/authorize/basic.rs#L25-L58)

Middleware chỉ giải mã Base64, tách username/password và kiểm tra username không rỗng.

```rust
let (username, password) = credentials.split_once(':').ok_or(())?;

if username.is_empty() {
    return Err(());
}

Ok(AuthUser {
    scheme: BASIC_SCHEME.to_string(),
    name: username.to_string(),
    password: password.to_string(),
    claims: None,
})
```

Sau đó, middleware lưu `AuthUser` và cho request tiếp tục mà không xác minh thông tin đăng nhập. Nếu ứng dụng tin tưởng middleware này như một lớp xác thực thực sự, bất kỳ username/password hợp lệ về cú pháp nào cũng có thể vượt qua.

[Test hiện tại](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/tests/test_authorize.rs#L72-L91) chỉ kiểm tra việc giải mã và lưu thông tin người dùng.

**Đề xuất:**

- Bổ sung trait `BasicCredentialsValidator` để ứng dụng xác thực thông tin đăng nhập.
- Chỉ tạo authenticated principal sau khi xác thực thành công.
- Không lưu mật khẩu plaintext trong `AuthUser`.
- Trả về `WWW-Authenticate` khi phản hồi 401.
- Nếu mục đích chỉ là đọc credentials để ứng dụng tự xác thực, đổi tên middleware và mô tả API để tránh hiểu nhầm.

### Bug 03. JWT sử dụng secret key mặc định công khai

**Mức độ: High - P1**

Vị trí: [src/configuration/jwt_auth_config.rs:10-18](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/configuration/jwt_auth_config.rs#L10-L18)

```rust
secret_key: "your_secret_key".to_string(),
token_expiration_seconds: 3600,
token_issuer: "your_app".to_string(),
token_audience: "your_audience".to_string(),
```

Nếu ứng dụng kích hoạt JWT middleware với cấu hình mặc định và thư viện JWT chấp nhận secret này, token có thể bị giả mạo.

Ngoài ra, `token_expiration_seconds` không được sử dụng trong `try_parse_jwt()`. Trường `exp` vẫn được thư viện JWT xác thực, nhưng cấu hình này không áp đặt thời hạn tối đa cho token.

**Đề xuất:** Bắt buộc cung cấp secret an toàn, kiểm tra cấu hình lúc startup và làm rõ ý nghĩa của `token_expiration_seconds`.

### Bug 04. MemoryCacheService có nguy cơ deadlock

**Mức độ: High - P1**

Vị trí: [src/services/memory_cache/memory_cache_service.rs:66-84](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/services/memory_cache/memory_cache_service.rs#L66-L84)

```rust
let type_map = self._inner.entry(type_id).or_default();
let new_item = || CacheItem::new(value_factory(), exp_seconds);

let entry = match type_map.entry(key.to_string()) {
    Entry::Occupied(mut entry) => {
        if entry.get().is_expired() {
            *entry.get_mut() = new_item();
        }
        entry.into_ref()
    }
    Entry::Vacant(entry) => entry.insert(new_item()),
};
```

`value_factory()` được thực thi khi các guard của `DashMap` vẫn đang được giữ.

```rust
cache.get_or_update::<u32, _>(
    "first",
    || cache.get::<u32>("second").unwrap_or(0),
    None,
);
```

Lệnh `get()` có thể phải lấy lại lock của shard đang bị giữ bởi chính thread hiện tại, dẫn đến deadlock. Điều này ảnh hưởng đến khả năng xử lý request của Tokio vì `DashMap` sử dụng lock đồng bộ.

**Đề xuất:** Thực thi callback bên ngoài lock, sau đó kiểm tra lại cache trước khi insert. Nếu cần bảo đảm factory chỉ chạy một lần, sử dụng cơ chế single-flight theo từng key.

### Bug 05. TLS handshake không có timeout

**Mức độ: High - P1**

Vị trí:

- [src/http_listener/hyper/hyper_server.rs:49-58](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/http_listener/hyper/hyper_server.rs#L49-L58)
- [src/http_listener/https/mod.rs:21-24](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/http_listener/https/mod.rs#L21-L24)

```rust
let stream = prepare_stream(stream);

tokio::spawn(async move {
    let stream = match stream.await {
        Ok(stream) => stream,
        Err(error) => {
            // ...
            return;
        }
    };
});
```

Timeout đọc HTTP header chỉ bắt đầu sau khi TLS handshake hoàn thành. Client không hoàn tất TLS handshake có thể giữ socket và task trong thời gian dài. Framework chưa giới hạn số lượng connection task được tạo tại vị trí này.

**Hậu quả:** Cạn socket, file descriptor hoặc bộ nhớ khi nhận nhiều kết nối không hoàn tất handshake.

**Đề xuất:** Thêm `tls_handshake_timeout`, bọc handshake bằng `tokio::time::timeout` và giới hạn số kết nối đồng thời bằng `Semaphore`.

### Bug 06. StaticFileMiddleware đọc toàn bộ file vào RAM

**Mức độ: High - P1**

Vị trí: [src/middleware/static_file.rs:85-94](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/middleware/static_file.rs#L85-L94)

```rust
FileRange::Full => {
    file.read_to_end(&mut response.body).await?;
    response.headers.set_content_length(response.body.len());
}
```

Request sử dụng Range được xử lý theo streaming, nhưng GET thông thường đọc toàn bộ file vào bộ nhớ.

Ước tính RAM chỉ riêng dữ liệu file, giả định mỗi request phục vụ file 100 MiB và đồng thời giữ toàn bộ nội dung:

| Số request | RAM |
|---:|---:|
| 1 | 100 MiB |
| 10 | 1000 MiB |
| 50 | 4,88 GiB |
| 100 | 9,77 GiB |

Chưa tính allocator, compression và các buffer khác.

**Đề xuất:** Dùng chung cơ chế streaming cho full GET và partial GET. Ghi từng chunk 64 KiB, tận dụng backpressure của response channel. Cần kiểm tra tương thích với compression middleware vốn xử lý buffered response.

### Bug 07. Feature websocket thiếu dependency base64

**Mức độ: High - P1**

Vị trí: [Cargo.toml:16-25](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/Cargo.toml#L16-L25)

```toml
basic_auth = ["dep:base64"]
websocket = ["dep:tokio-tungstenite"]
```

Trong [web_sockets/mod.rs:6](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/middleware/web_sockets/mod.rs#L6):

```rust
use base64::{Engine as _, engine::general_purpose::STANDARD};
```

Khi chỉ bật feature `websocket` mà không bật `basic_auth`, dependency `base64` không được kích hoạt. Lỗi có thể bị bỏ sót nếu chỉ kiểm tra bằng `--all-features`.

**Cách sửa:**

```toml
websocket = ["dep:tokio-tungstenite", "dep:base64"]
```

Ngoài ra, `tests/test_authorize.rs` sử dụng cả hai feature `basic_auth` và `jwt_auth` nhưng chưa khai báo `required-features` tương ứng:

```toml
[[test]]
name = "test_authorize"
required-features = ["controller", "basic_auth", "jwt_auth"]
```

### Bug 08. BufferStream::read_exact không đọc đủ số byte yêu cầu

**Mức độ: High - P1**

Vị trí: [src/utils/buffered_stream.rs:196-202](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/utils/buffered_stream.rs#L196-L202)

```rust
pub async fn read_exact(&mut self, size: usize) -> Result<Vec<u8>, BodyError> {
    let mut result = Vec::new();
    result.resize(size, 0);
    let true_size = self.read(&mut result).await?;
    result.truncate(true_size);
    Ok(result)
}
```

Hàm `read()` chỉ đọc tối đa một data frame có dữ liệu. Vì vậy, `read_exact()` không bảo đảm đọc đúng số byte yêu cầu.

| Thông số | Giá trị |
|---|---|
| Kích thước yêu cầu | 1024 bytes |
| Frame thứ nhất | 256 bytes |
| Frame thứ hai | 768 bytes |
| Kết quả hiện tại | 256 bytes |
| Kết quả mong đợi | 1024 bytes |

Có thể gây lỗi khi đọc binary protocol, upload file hoặc dữ liệu được chia thành nhiều HTTP frame.

**Cách sửa đề xuất:**

```rust
pub async fn read_exact(&mut self, size: usize) -> Result<Vec<u8>, BodyError> {
    let mut result = vec![0; size];
    let mut offset = 0;

    while offset < size {
        let count = self.read(&mut result[offset..]).await?;

        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        offset += count;
    }

    Ok(result)
}
```

Cũng nên giới hạn kích thước cấp phát nếu `size` bắt nguồn từ dữ liệu do client cung cấp.

### Bug 09. Đường dẫn cấu hình mặc định không tương thích Linux

**Mức độ: High - P1**

Vị trí: [src/services/configuration/configuration_service.rs:143-152](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/services/configuration/configuration_service.rs#L143-L152)

```rust
_self.add_toml_file(r".\appsettings.toml", true);
```

```rust
format!("{}\\appsettings.toml", get_executable_folder())
```

Trên Linux, dấu backslash không phải ký tự phân cách thư mục. Framework có thể không tìm thấy `appsettings.toml` khi deploy bằng Docker hoặc Linux server.

Ngay cả trên Windows, một đường dẫn dựa vào working directory, trong khi đường dẫn còn lại dựa vào executable directory. Hai thư mục này không nhất thiết giống nhau.

**Đề xuất:** Xác định thống nhất thư mục cấu hình và sử dụng `PathBuf::join()`.

```rust
let config_path = PathBuf::from(get_executable_folder())
    .join("appsettings.toml");
```

### Bug 10. Configuration reload không bảo đảm thứ tự ưu tiên

**Mức độ: Medium - P2**

Vị trí: [src/services/configuration/configuration_service.rs:261-277](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/services/configuration/configuration_service.rs#L261-L277)

Khi startup, configuration được load theo thứ tự đăng ký, file đăng ký sau có độ ưu tiên cao hơn. Khi reload, framework lại duyệt `HashSet<PathBuf>` chứa các file thay đổi.

```rust
pub(crate) async fn reload_toml_file_paths(
    &self,
    file_paths: HashSet<PathBuf>,
) {
    for file_path in file_paths {
        // ...
    }
}
```

- Nhiều file thay đổi đồng thời thì thứ tự ghi đè không được bảo đảm.
- File có độ ưu tiên thấp thay đổi có thể ghi đè cấu hình của file có độ ưu tiên cao dù file ưu tiên cao vẫn tồn tại.

| File | Startup | Sau khi sửa file cơ sở |
|---|---:|---:|
| `appsettings.toml` | 100 | 150 |
| `appsettings.production.toml` | 200 | 200 |
| Giá trị thực tế | 200 | 150 |
| Giá trị mong đợi | 200 | 200 |

**Đề xuất:** Khi reload, tính lại giá trị hiệu lực theo đúng thứ tự đăng ký hoặc xây dựng các configuration layer độc lập.

### Bug 11. Panic handler giữ lại HTTP header của response cũ

**Mức độ: Medium - P2**

Vị trí: [src/http_listener/handle_error.rs:57-63](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/http_listener/handle_error.rs#L57-L63)

```rust
http_context.response.status_code =
    StatusCode::INTERNAL_SERVER_ERROR;

http_context.response.headers.insert(
    CONTENT_TYPE,
    HeaderValue::from_static("text/plain; charset=utf-8"),
);

http_context.response.body =
    b"Internal Server Error".to_vec();
```

Nếu handler đã thiết lập các header rồi mới panic, chúng có thể vẫn tồn tại trong response 500: `Content-Encoding`, `Content-Range`, `Content-Disposition`, `ETag`, `Location`, `Cache-Control`.

Ví dụ, `Content-Encoding: gzip` vẫn tồn tại nhưng body thực tế là plaintext. Client sẽ không giải mã được response.

`RequestTimeoutMiddleware` đã có logic dọn dẹp nhiều header tương tự, nhưng panic handler chưa áp dụng.

**Đề xuất:** Tách thành hàm dùng chung như `reset_error_response()` cho timeout, panic và action result error. Giữ lại những header bảo mật hoặc CORS phù hợp.

### Bug 12. WebSocket keep-alive có thể ngắt kết nối còn hoạt động

**Mức độ: Medium - P2**

Vị trí: [src/middleware/web_sockets/socket.rs:166-196](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/middleware/web_sockets/socket.rs#L166-L196)

```rust
received = reader.next(), if pending_message.is_none() => {
    // ...
}
```

Khi application xử lý message chậm, receive queue bị đầy và `pending_message` chứa dữ liệu chưa chuyển giao, driver sẽ ngừng đọc WebSocket stream. Tuy nhiên, heartbeat timer vẫn hoạt động.

Luồng lỗi:

1. Client gửi data message.
2. Receive queue đầy.
3. Driver tạm dừng đọc stream.
4. Client gửi Pong đúng hạn nhưng server chưa đọc được.
5. Keep-alive timeout đóng kết nối dù client vẫn hoạt động.

**Đề xuất:** Phân biệt timeout do client không phản hồi với timeout do application backpressure. Bổ sung test với receive queue đầy và client vẫn trả Pong.

### Bug 13. Background service không gắn với vòng đời Application

**Mức độ: Medium - P2**

Vị trí: [src/application/application.rs:29-36](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/application/application.rs#L29-L36)

```rust
tokio::spawn(async move {
    LOGGER::info(format!("Starting background service: {}", name));
    service.invoke_async().await;
});
```

`JoinHandle` không được lưu lại. Khi `Application::run()` kết thúc hoặc bị cancel, background service vẫn có thể tiếp tục hoạt động nếu Tokio runtime còn tồn tại. Connection task cũng có vấn đề tương tự.

Hậu quả:

- File watcher vẫn hoạt động sau khi application dừng.
- Background task giữ lại singleton service.
- Restart application trong cùng runtime có thể tạo nhiều background service trùng nhau.
- Không có cơ chế graceful shutdown đầy đủ.

**Đề xuất:** Quản lý task bằng `JoinSet` và `CancellationToken`, đồng thời cung cấp API shutdown cho application.

### Bug 14. CORS có thể cho phép mọi origin sử dụng credentials

**Mức độ: High - P1, phụ thuộc cấu hình**

Vị trí:

- [src/configuration/cors_config.rs:3-51](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/configuration/cors_config.rs#L3-L51)
- [src/middleware/cors.rs:41-66](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/middleware/cors.rs#L41-L66)

Các helper method có xử lý việc kết hợp wildcard origin và credentials, nhưng các field đều là `pub`. Cấu hình sau vẫn có thể được tạo:

```rust
CorsConfiguration {
    allow_credentials: true,
    ..Default::default()
}
```

Mặc định `allowed_origins` chứa `"*"`. Middleware phản chiếu giá trị Origin của request thay vì trả wildcard trực tiếp. Do đó, một origin bất kỳ có thể được phép sử dụng credentials. Mức độ ảnh hưởng thực tế phụ thuộc cookie policy và phương thức xác thực của ứng dụng.

**Đề xuất:** Validate cấu hình tại constructor, không chỉ dựa vào helper method để bảo đảm invariant.

### Bug 15. Request body vượt giới hạn trả về sai HTTP status

**Mức độ: Medium - P2**

Vị trí:

- [src/controller/action_params/body_reader.rs:6-9](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/controller/action_params/body_reader.rs#L6-L9)
- [src/controller/action_params/error.rs:35-46](https://github.com/kourain/asp_dot_rust/blob/8bceaebad9ca4d13e387d3c3130fa04e614fd64f/src/controller/action_params/error.rs#L35-L46)

Nếu request khai báo `Content-Length` vượt giới hạn, Hyper service trả về 413. Nhưng nếu request không khai báo trước độ dài và vượt giới hạn trong quá trình đọc stream, lỗi được chuyển thành:

```rust
BindError::BodyRead(e.to_string())
```

Sau đó trả về 400.

| Request vượt giới hạn | HTTP status hiện tại | Mong đợi |
|---|---:|---:|
| Có Content-Length vượt mức | 413 | 413 |
| Chunked body vượt mức khi binding | 400 | 413 |

Việc chuyển error thành `String` quá sớm cũng làm mất thông tin kiểu lỗi.

**Đề xuất:** Bổ sung variant `BindError::PayloadTooLarge` và giữ nguyên thông tin `LengthLimitError` trong quá trình xử lý.

## 4. Checklist regression test cần bổ sung

- [ ] HttpContext: kiểm tra aliasing bằng Miri, kiểm tra clone và concurrency.
- [ ] Authentication: sai password, sai username, secret mặc định, JWT hết hạn.
- [ ] MemoryCacheService: factory truy cập lồng nhau vào cache.
- [ ] HTTPS listener: TLS handshake timeout và connection limit.
- [ ] Static files: file lớn, concurrent requests và backpressure.
- [ ] Cargo features: biên dịch độc lập từng feature và các tổ hợp.
- [ ] BufferStream: read_exact qua nhiều frame, UnexpectedEof.
- [ ] Configuration: Linux path và reload nhiều file cùng lúc.
- [ ] HTTP response: panic sau khi set Content-Encoding hoặc Content-Range.
- [ ] WebSocket: receive queue đầy trong khi client phản hồi Pong.
- [ ] Application lifecycle: shutdown và restart trong cùng Tokio runtime.
- [ ] CORS: wildcard origin kết hợp credentials.
- [ ] Body limit: chunked request vượt max_request_body_size.

## 5. Các lệnh kiểm tra cần chạy

Không nên chỉ sử dụng `cargo test --all-features` vì có thể che giấu lỗi dependency giữa các feature. Để kiểm tra độc lập từng feature, sử dụng `--no-default-features`.

```bash
git switch dev
git pull --ff-only origin dev

cargo fmt --all -- --check

cargo check --lib --no-default-features
cargo check --lib --no-default-features --features controller
cargo check --lib --no-default-features --features basic_auth
cargo check --lib --no-default-features --features jwt_auth
cargo check --lib --no-default-features --features https
cargo check --lib --no-default-features --features websocket
cargo check --all-targets --all-features

cargo clippy --all-targets --all-features -- -D warnings

cargo test
cargo test --all-features
cargo test --all-features --release

cargo +nightly miri test --lib
cargo audit
```

Miri nên được sử dụng thêm với regression test riêng dành cho `HttpContext`, tránh phụ thuộc vào việc khởi tạo HTTP server thật. `cargo audit` yêu cầu cài đặt cargo-audit; Miri yêu cầu nightly toolchain và component tương ứng.

## 6. Đề xuất thứ tự sửa lỗi

| Giai đoạn | Phạm vi | Mục tiêu |
|---|---|---|
| 1 | HttpContext, Basic Auth, JWT, CORS | Memory safety và security; xử lý trước khi phát hành |
| 2 | Memory cache, TLS, static files, BufferStream, WebSocket | Hạn chế deadlock, cạn tài nguyên và lỗi khi tải cao |
| 3 | Configuration, lifecycle, error handling, HTTP semantics | Tính nhất quán và khả năng vận hành |
| 4 | Feature matrix, Miri, Clippy, Linux, Windows, release mode | CI và regression tests |

## 7. Đánh giá tổng thể

Các nền tảng tích cực trong phần mã nguồn đã rà soát:

- Dependency injection có kiểm tra circular dependency và captive dependency.
- Singleton và scoped service sử dụng `OnceCell`.
- HTTP response streaming có backpressure.
- Static file có kiểm tra canonical path.
- Rate limiting có cleanup và khóa theo entry.
- Configuration snapshot sử dụng `ArcSwapOption`.
- WebSocket có cơ chế quản lý driver và heartbeat.

Vấn đề lớn nhất vẫn là `UnsafeArcMut`. Việc sử dụng `UnsafeCell`, `Arc`, `Clone`, `DerefMut` cùng với `unsafe impl Sync` trong triển khai hiện tại phá vỡ bảo đảm an toàn bộ nhớ của Rust. Đây không chỉ là lỗi nghiệp vụ mà là lỗi soundness trong API nền tảng của framework.

**Chưa khuyến nghị đưa phiên bản được kiểm tra lên production trước khi giải quyết vấn đề HttpContext và Authentication.**

## 8. Giới hạn kiểm tra

- Đây là báo cáo static code review trên commit `8bceaebad9ca`, tập trung vào core runtime, HTTP listener, middleware, dependency injection, configuration, cache và WebSocket.
- Chưa chạy Cargo, Miri, stress test, fuzz test hoặc dependency audit trong đợt kiểm tra.
- Chưa rà soát toàn bộ procedural macro và toàn bộ test suite.
- Các phát hiện dựa trên phân tích mã nguồn, chưa phải báo cáo kiểm thử runtime hoàn chỉnh. Mức độ ưu tiên là đánh giá đề xuất, cần xác nhận theo cách triển khai thực tế.
- Chưa sửa mã nguồn, commit, push hoặc thay đổi bất kỳ file nào trong repository.
- File Markdown này xuất lại báo cáo trước đó, không phải đợt kiểm tra mới của nhánh `dev`.

