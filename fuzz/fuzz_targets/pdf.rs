//! A PDF in the vault: opened, each page's size and text, its outline, the first page drawn small.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_engine::media::pdf::PdfFile;

fuzz_target!(|bytes: &[u8]| {
    // Pyrite runs hayro behind `catch_unwind` (a PDF can be anything): a panic it catches is the
    // PDF found unreadable, not a crash. One that escapes still ends the run.
    static QUIET: std::sync::Once = std::sync::Once::new();
    QUIET.call_once(|| std::panic::set_hook(Box::new(|_| {})));
    let Ok(pdf) = PdfFile::read(bytes.to_vec()) else { return };
    let _ = pdf.outline();
    for page in 0..pdf.pages().min(4) {
        let _ = pdf.page_size(page);
        let _ = pdf.text(page);
    }
    let _ = pdf.render(0, 0.1);
});
