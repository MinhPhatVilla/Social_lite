# Social Lite

Dùng Zalo, YouTube, Messenger, Facebook, TikTok, Google Sheets, Spotify, ChatGPT, Gmail và Threads trong một cửa sổ trên Windows x64. Chọn dịch vụ trên thanh bên để mở. Social Lite chỉ tải dịch vụ khi bạn chọn.

## Tải cho Windows 64 bit

**[Tải social-lite.exe](https://github.com/MinhPhatVilla/Social_lite/releases/latest/download/social-lite.exe)** · [Xem các bản phát hành](https://github.com/MinhPhatVilla/Social_lite/releases)

Mở tệp đã tải để chạy ứng dụng. Nếu máy thiếu WebView2 Runtime, hãy cài [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

**[Tải bản ZIP 2.0.1 dự phòng](https://github.com/MinhPhatVilla/Social_lite/raw/refs/heads/main/downloads/Social-Lite-2.0.1-Windows-x64.zip)** · [Mã kiểm tra SHA-256](downloads/SHA256SUMS.txt)

Nếu dùng bản ZIP, hãy giải nén toàn bộ thư mục và giữ `WebView2Loader.dll` cạnh `social-lite.exe`. Nếu đang dùng phiên bản cũ, hãy lưu công việc và chọn **Thoát hoàn toàn** từ biểu tượng Social Lite ở khay hệ thống trước khi mở bản mới.

## Sử dụng

- **Alt + X** để ẩn hoặc hiện cửa sổ.
- **Ctrl + 6** để mở Google Sheets. Nhấn ảnh đại diện ở trang danh sách rồi chọn tài khoản khác để chuyển ngay trong tab hiện tại.
- Social Lite nhớ số thứ tự tài khoản Sheets trên máy. Sau khi đăng xuất hoặc thay đổi thứ tự đăng nhập Google, bạn có thể cần chọn lại.
- **F5** để tải lại tab. Hãy kiểm tra các thay đổi chưa đồng bộ trước khi tải lại.

Dữ liệu trình duyệt được lưu trong `%LOCALAPPDATA%\SocialLite\UserData`. Không chia sẻ thư mục này.

## Biên dịch

Trên Windows x64, cài Rust với toolchain MSVC, Visual Studio Build Tools có C++ và Windows SDK. Dùng Node.js 22.8 trở lên cho kiểm thử JavaScript.

```powershell
cargo test --locked --workspace
cargo build --locked --release -p social-lite
node test-ipc.cjs target/release/social-lite.exe
```

Bản MSVC liên kết tĩnh WebView2 Loader. Bản GNU cần thêm `WebView2Loader.dll` x64. Cả hai dùng WebView2 Runtime của Microsoft.

Khi phát hành phiên bản mới, đồng bộ số phiên bản trong `Cargo.toml`, `Cargo.lock` và `VERSION`. Khi `VERSION` thay đổi trên nhánh `main`, GitHub Actions kiểm thử, biên dịch và đăng tệp chạy cùng mã SHA-256 lên GitHub Releases.

## Nguồn và giấy phép

Phát triển từ [Zalo Lite của Longdev1701](https://github.com/Longdev1701/Zalo_lite_save_ram) theo [giấy phép MIT](LICENSE). Bản [Wry](vendor/wry) đi kèm đã được chỉnh để WebView2 không tạo biến toàn cục `window.ipc` trùng tên với hàm của Google Sheets. Xem [giấy phép MIT của Wry](vendor/wry/LICENSE-MIT) và [Apache 2.0](vendor/wry/LICENSE-APACHE).

Social Lite là ứng dụng độc lập. Tên và biểu tượng các dịch vụ thuộc về chủ sở hữu tương ứng.
