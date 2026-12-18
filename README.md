# Social Lite

Dùng Zalo, YouTube, Messenger, Facebook, TikTok, Google Sheets, Spotify, ChatGPT, Gmail và Threads trong một cửa sổ trên Windows x64. Chọn dịch vụ trên thanh bên để mở. Social Lite chỉ tải dịch vụ khi bạn chọn.

## Tải cho Windows 64 bit

**[Tải social-lite.exe](https://github.com/MinhPhatVilla/Social_lite/releases/latest/download/social-lite.exe)** · [Xem các bản phát hành](https://github.com/MinhPhatVilla/Social_lite/releases)

Mở tệp đã tải để chạy ứng dụng. Nếu máy thiếu WebView2 Runtime, hãy cài [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

**[Tải bản ZIP 2.0.5 dự phòng](https://github.com/MinhPhatVilla/Social_lite/raw/refs/heads/main/downloads/Social-Lite-2.0.5-Windows-x64.zip)** · [Mã kiểm tra SHA-256](downloads/SHA256SUMS.txt)

Nếu dùng bản ZIP, hãy giải nén toàn bộ thư mục và giữ `WebView2Loader.dll` cạnh `social-lite.exe`. Nếu đang dùng phiên bản cũ, hãy lưu công việc và chọn **Thoát hoàn toàn** từ biểu tượng Social Lite ở khay hệ thống trước khi mở bản mới.

## Sử dụng

- **Alt + X** để ẩn hoặc hiện cửa sổ.
- Số đỏ trên biểu tượng bên trái cho biết số chưa đọc do dịch vụ cung cấp. Từ 100 trở lên, biểu tượng hiện **99+**. Social Lite không bật thông báo nổi cho tin mới.
- Chỉ các tab đang chạy mới hiện số. Nhấp chuột phải vào biểu tượng để đóng tab. Tab đang ngủ sẽ cập nhật lại khi bạn mở nó.
- **Ctrl + 6** để mở Google Sheets. Nhấn ảnh đại diện ở trang danh sách rồi chọn tài khoản khác để chuyển ngay trong tab hiện tại.
- Trong Google Sheets, giữ **Ctrl** và lăn chuột hoặc nhấn **Ctrl + dấu cộng** và **Ctrl + dấu trừ** để thu phóng. Nhấn **Ctrl + 0** để về 100%.
- Nhấn liên kết nhóm `zalo.me/g/…` trong Sheets để mở cuộc trò chuyện trong tab Zalo. Nếu chưa đăng nhập, hãy đăng nhập Zalo Web ngay trong tab này. Nếu chưa là thành viên, bạn có thể xem lời mời và tự chọn tham gia.
- **Ctrl + 7** để mở Spotify. Nhấn nút loa trên thanh bên để bật lại tiếng nếu tab hoặc trình phát Spotify đang tắt tiếng.
- Social Lite nhớ số thứ tự tài khoản Sheets trên máy. Sau khi đăng xuất hoặc thay đổi thứ tự đăng nhập Google, bạn có thể cần chọn lại.
- **F5** để tải lại tab. Hãy kiểm tra các thay đổi chưa đồng bộ trước khi tải lại.

Dữ liệu trình duyệt được lưu trong `%LOCALAPPDATA%\SocialLite\UserData`. Không chia sẻ thư mục này.

## Cập nhật ngay trong ứng dụng

Social Lite kiểm tra GitHub Releases sau khi mở khoảng 12 giây, sau đó mỗi 6 giờ. Khi có bản mới, thanh phía trên nội dung hiển thị các thay đổi. Lưu công việc rồi nhấn **Cập nhật ngay** để tải, kiểm tra tệp và khởi động lại. Nếu đang mở tab có thể chứa bản nháp, ứng dụng sẽ hỏi trước khi khởi động lại.

Chọn **Để sau** để ẩn lời nhắc cho phiên bản đó đến lần chạy tiếp theo. Nhấp chuột phải vào logo Social Lite ở đầu thanh bên để kiểm tra lại bất kỳ lúc nào. Khi xem toàn màn hình, hãy thoát toàn màn hình để thấy thanh cập nhật.

Người dùng v2.0.1 có thể cập nhật lần đầu từ menu chuột phải dưới khay hệ thống. Với bản v2.0.0 dùng nguồn cập nhật cũ, hãy tải tệp mới từ liên kết bên trên một lần.

## Biên dịch

Trên Windows x64, cài Rust với toolchain MSVC, Visual Studio Build Tools có C++ và Windows SDK. Dùng Node.js 22.8 trở lên cho kiểm thử JavaScript.

```powershell
cargo test --locked --workspace
cargo build --locked --release -p social-lite
node test-ipc.cjs target/release/social-lite.exe
node test-badges.cjs target/release/social-lite.exe
```

Bản MSVC liên kết tĩnh WebView2 Loader. Bản GNU cần thêm `WebView2Loader.dll` x64. Cả hai dùng WebView2 Runtime của Microsoft.

Khi phát hành phiên bản mới, đồng bộ số phiên bản trong `Cargo.toml`, `Cargo.lock` và `VERSION`. Viết tối đa ba dòng ngắn bắt đầu bằng `- ` trong `RELEASE.md` để đưa vào thanh cập nhật. Khi `VERSION` thay đổi trên nhánh `main`, GitHub Actions kiểm thử, biên dịch và đăng tệp chạy cùng mã SHA-256 lên GitHub Releases.

## Nguồn và giấy phép

Phát triển từ [Zalo Lite của Longdev1701](https://github.com/Longdev1701/Zalo_lite_save_ram) theo [giấy phép MIT](LICENSE). Bản [Wry](vendor/wry) đi kèm đã được chỉnh để WebView2 không tạo biến toàn cục `window.ipc` trùng tên với hàm của Google Sheets. Xem [giấy phép MIT của Wry](vendor/wry/LICENSE-MIT) và [Apache 2.0](vendor/wry/LICENSE-APACHE).

Social Lite là ứng dụng độc lập. Tên và biểu tượng các dịch vụ thuộc về chủ sở hữu tương ứng.
