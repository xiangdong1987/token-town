//! 官方 16 色调色板，来自 `contrib/palette.hex`，编译期解析。

/// 16 色调色板（RGB），顺序与文件一致（明度从暗到亮）。
pub const PALETTE: [[u8; 3]; 16] = parse(include_str!("../../../contrib/palette.hex"));

const fn hex_digit(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => panic!("palette.hex 含非法十六进制字符"),
    }
}

/// 逐行解析 `#rrggbb`；行数不是 16 或格式不对则编译失败。
const fn parse(text: &str) -> [[u8; 3]; 16] {
    let bytes = text.as_bytes();
    let mut out = [[0u8; 3]; 16];
    let mut count = 0;
    let mut i = 0;
    while i < bytes.len() {
        let mut end = i;
        while end < bytes.len() && bytes[end] != b'\n' {
            end += 1;
        }
        // 去掉行尾 \r。
        let mut line_end = end;
        if line_end > i && bytes[line_end - 1] == b'\r' {
            line_end -= 1;
        }
        if line_end > i {
            assert!(count < 16, "palette.hex 超过 16 行");
            assert!(
                line_end - i == 7 && bytes[i] == b'#',
                "palette.hex 每行必须是 #rrggbb"
            );
            let mut c = 0;
            while c < 3 {
                let p = i + 1 + c * 2;
                out[count][c] = hex_digit(bytes[p]) * 16 + hex_digit(bytes[p + 1]);
                c += 1;
            }
            count += 1;
        }
        i = end + 1;
    }
    assert!(count == 16, "palette.hex 必须正好 16 行");
    out
}
