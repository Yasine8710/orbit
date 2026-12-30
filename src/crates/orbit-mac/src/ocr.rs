//! Screen text with Apple's Vision framework, in this process. Local only: no network, no temp file, nothing logged.
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSLocale, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

pub use orbit_core::ocr_text::{tidy, OcrResult};

/// Reads the text in a PNG. Run it off the UI thread: it waits for Vision.
pub fn recognize_text(png: &[u8]) -> OcrResult {
    autoreleasepool(|_| {
        // If Vision refuses the languages together, once more with its own choice.
        run(png, true)
            .or_else(|_| run(png, false))
            .map_or(OcrResult::Failed, |lines| OcrResult::Text(tidy(&lines)))
    })
}

fn run(png: &[u8], choose: bool) -> Result<Vec<String>, Retained<NSError>> {
    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);
    request.setAutomaticallyDetectsLanguage(true);
    if choose {
        // SAFETY: a plain query on the live request; the result is an array of strings.
        let known = unsafe { request.supportedRecognitionLanguagesAndReturnError() }?;
        let langs: Vec<_> =
            pick_languages(&strings(&known), &strings(&NSLocale::preferredLanguages()))
                .iter()
                .map(|l| NSString::from_str(l))
                .collect();
        if !langs.is_empty() {
            request.setRecognitionLanguages(&NSArray::from_retained_slice(&langs));
        }
    }
    let handler = VNImageRequestHandler::initWithData_options(
        VNImageRequestHandler::alloc(),
        &NSData::with_bytes(png),
        &NSDictionary::new(),
    );
    let base: &VNRequest = &request;
    handler.performRequests_error(&NSArray::from_slice(&[base]))?;
    let lines = request.results().map(|found| {
        found
            .iter()
            .filter_map(|line| line.topCandidates(1).firstObject())
            .map(|text| text.string().to_string())
            .collect()
    });
    Ok(lines.unwrap_or_default())
}

fn strings(a: &NSArray<NSString>) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

/// The user's languages in their order, then English and Arabic: Vision looks only for the languages it is given. Those this
/// macOS cannot read are left out (Arabic came with macOS 15).
fn pick_languages(known: &[String], user: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for want in user.iter().map(String::as_str).chain(["en-US", "ar-SA"]) {
        let base = |l: &str| l.split('-').next().unwrap_or("").to_ascii_lowercase();
        let found = known
            .iter()
            // "zh-Hant-TW" is "zh-Hant", never "zh-Hans"; "fr-CA" is read as "fr-FR".
            .find(|k| want == k.as_str() || want.starts_with(&format!("{k}-")))
            .or_else(|| known.iter().find(|k| base(k) == base(want)));
        if let Some(k) = found.filter(|k| !out.contains(k)) {
            out.push(k.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_follow_the_user_and_what_macos_can_read() {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let known = v(&["en-US", "fr-FR", "zh-Hans", "zh-Hant", "ar-SA"]);
        assert_eq!(
            pick_languages(&known, &v(&["fr-CA", "en-GB"])),
            v(&["fr-FR", "en-US", "ar-SA"])
        );
        assert_eq!(
            pick_languages(&known, &v(&["zh-Hant-TW"])),
            v(&["zh-Hant", "en-US", "ar-SA"])
        );
        assert_eq!(
            pick_languages(&known, &v(&["ar-TN", "fr-TN"])),
            v(&["ar-SA", "fr-FR", "en-US"])
        );
        assert_eq!(
            pick_languages(&v(&["en-US"]), &v(&["fa-IR"])),
            v(&["en-US"])
        );
    }

    #[test]
    fn a_broken_picture_fails() {
        assert!(matches!(recognize_text(b"not a png"), OcrResult::Failed));
    }
}
