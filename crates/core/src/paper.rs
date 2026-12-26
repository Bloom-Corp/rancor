//! A PDF with a picture on every page. Pictures go in as the JPEG files they are, so nothing is made worse on the way.

/// A page: how many pixels the picture has, and the picture itself.
pub struct Page {
    pub w: u32,
    pub h: u32,
    pub jpeg: Vec<u8>,
}
/// A4 in points.
const PAPER: (f64, f64) = (595.0, 842.0);

/// Where a picture goes on a sheet that lies the way it needs: the sheet, and the picture from its lower left corner.
fn lay(w: u32, h: u32) -> ((f64, f64), [f64; 4]) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let paper = if w > h { (PAPER.1, PAPER.0) } else { PAPER };
    let k = (paper.0 / w).min(paper.1 / h);
    let (a, b) = (w * k, h * k);
    (paper, [(paper.0 - a) / 2.0, (paper.1 - b) / 2.0, a, b])
}
pub fn pdf(pages: &[Page]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut at: Vec<usize> = vec![];
    let mut put = |out: &mut Vec<u8>, head: String, stream: Option<&[u8]>| {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{head}\n", at.len()).bytes());
        if let Some(s) = stream {
            out.extend(b"stream\n");
            out.extend(s);
            out.extend(b"\nendstream\n");
        }
        out.extend(b"endobj\n");
    };
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 3 + i * 3)).collect();
    put(&mut out, "<< /Type /Catalog /Pages 2 0 R >>".into(), None);
    put(&mut out, format!("<< /Type /Pages /Count {} /Kids [ {kids}] >>", pages.len()), None);
    for (i, p) in pages.iter().enumerate() {
        let n = 3 + i * 3;
        let (paper, [x, y, w, h]) = lay(p.w, p.h);
        put(&mut out, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /XObject << /P {} 0 R >> >> /Contents {} 0 R >>", paper.0, paper.1, n + 1, n + 2), None);
        let head = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>", p.w, p.h, p.jpeg.len());
        put(&mut out, head, Some(&p.jpeg));
        let draw = format!("q {w:.2} 0 0 {h:.2} {x:.2} {y:.2} cm /P Do Q");
        put(&mut out, format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()));
    }
    let start = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n", at.len() + 1).bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_part_is_where_the_list_says() {
        let b = pdf(&[Page { w: 400, h: 300, jpeg: vec![1, 2, 3] }, Page { w: 300, h: 400, jpeg: vec![9; 50] }]);
        let find = |s: &[u8], from: usize| b[from..].windows(s.len()).position(|w| w == s).map(|i| i + from);
        let xref = find(b"xref\n0 9\n", 0).unwrap();
        for n in 1..=8 {
            let line = std::str::from_utf8(&b[xref + 9 + n * 20..][..20]).unwrap();
            assert_eq!(line.len(), 20);
            let at: usize = line[..10].parse().unwrap();
            assert!(b[at..].starts_with(format!("{n} 0 obj\n").as_bytes()), "{n}");
        }
        assert!(b.ends_with(format!("startxref\n{xref}\n%%EOF\n").as_bytes()));
    }
    #[test]
    fn the_sheet_lies_the_way_of_the_picture() {
        let (paper, r) = lay(4000, 3000);
        assert!(paper.0 > paper.1 && (r[2] / r[3] - 4.0 / 3.0).abs() < 1e-9);
        let (paper, r) = lay(100, 5000);
        assert!(paper.0 < paper.1 && r[3] == paper.1 && r[0] > 280.0);
    }
}
