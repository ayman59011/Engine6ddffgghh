//! Arabic and English, and the order in which mixed text is drawn.
use eframe::egui::text::{ByteIndex, LayoutJob, LayoutSection, TextFormat};
use eframe::egui::{Color32, Context, FontId};
use std::sync::atomic::{AtomicBool, Ordering};
use unicode_bidi::{BidiInfo, Level};

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

/// Whether the interface is Arabic and laid out from the right.
pub fn rtl() -> bool {
    !ENGLISH.load(Ordering::Relaxed)
}

/// The words for the chosen language. Both are written side by side, so neither can be missing.
pub fn t(arabic: &'static str, english: &'static str) -> &'static str {
    if rtl() {
        arabic
    } else {
        english
    }
}

fn is_arabic(c: char) -> bool {
    matches!(c, '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{8a0}'..='\u{8ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}

/// Splits a line into pieces in the order they are drawn, left to right.
/// egui joins the letters inside a piece but does not order the words.
fn visual(line: &str) -> Vec<String> {
    if !line.chars().any(is_arabic) {
        return vec![line.to_string()];
    }
    // A size such as 1920×1080 keeps its order. The stand-in is a letter with as many bytes.
    let sizes = line.replace('×', "Ø");
    let info = BidiInfo::new(&sizes, Some(Level::rtl()));
    let Some(paragraph) = info.paragraphs.first() else { return vec![line.to_string()] };
    let (levels, runs) = info.visual_runs(paragraph, paragraph.range.clone());
    let mut out = Vec::new();
    for run in runs {
        let text = &line[run.clone()];
        if levels[run.start].is_ltr() {
            // Letters beside them would say the direction, but alone ١٢٣ is turned round when it is shaped.
            let digits = text.chars().any(|c| matches!(c, '٠'..='٩')) && !text.chars().any(char::is_alphabetic);
            out.push(if digits { text.chars().rev().collect() } else { text.to_string() });
            continue;
        }
        let mut pieces = Vec::new();
        for piece in text.split_inclusive(char::is_whitespace) {
            let word = piece.trim_end();
            pieces.push(if word.chars().any(is_arabic) { word.to_string() } else { mirror(word) });
            pieces.push(piece[word.len()..].to_string());
        }
        out.extend(pieces.into_iter().rev().filter(|p| !p.is_empty()));
    }
    out
}

/// Punctuation on its own in a right-to-left run.
fn mirror(s: &str) -> String {
    s.chars()
        .rev()
        .map(|c| match c {
            '(' => ')',
            ')' => '(',
            '[' => ']',
            ']' => '[',
            '<' => '>',
            '>' => '<',
            '«' => '»',
            '»' => '«',
            c => c,
        })
        .collect()
}

/// Adds a piece that is shaped on its own. `LayoutJob::append` would join it to the one before.
fn add(job: &mut LayoutJob, piece: &str, format: &TextFormat) {
    let start = job.text.len();
    job.text.push_str(piece);
    job.sections.push(LayoutSection::new(ByteIndex(start)..ByteIndex(job.text.len()), format.clone()));
}

/// Lays out text no wider than `wrap`, each line in its reading order.
pub fn layout(ctx: &Context, text: &str, size: f32, color: Color32, wrap: f32) -> LayoutJob {
    let font = FontId::proportional(size);
    let format = TextFormat { font_id: font.clone(), color, ..TextFormat::default() };
    let mut job = LayoutJob { wrap: eframe::egui::text::TextWrapping::no_max_width(), ..LayoutJob::default() };
    let width = |s: &str| {
        let mut job = LayoutJob::default();
        visual(s).iter().for_each(|p| add(&mut job, p, &format));
        ctx.fonts_mut(|f| f.layout_job(job).size().x)
    };
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        if !wrap.is_finite() || width(paragraph) <= wrap {
            lines.push(paragraph.to_string());
            continue;
        }
        let mut line = String::new();
        for word in paragraph.split_inclusive(' ') {
            if !line.is_empty() && width(&format!("{line}{}", word.trim_end())) > wrap {
                lines.push(std::mem::take(&mut line));
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            add(&mut job, "\n", &format);
        }
        visual(line.trim_end()).iter().for_each(|p| add(&mut job, p, &format));
    }
    // A reply in English inside the Arabic interface still reads from the left.
    if text.chars().any(is_arabic) {
        job.halign = eframe::egui::Align::RIGHT;
    }
    job
}

/// Messages from the engine, which are English for AI apps, in the user's language.
pub fn explain(message: &str) -> String {
    if !rtl() {
        return message.to_string();
    }
    let known = [
        ("the cut must be inside", "ضع خط الوقت داخل المقطع لتقصّه"),
        ("a shape has 3 to", "الشكل يحتاج من 3 إلى 200 نقطة"),
        ("nothing moves in a frozen clip", "المقطع مجمّد، فلا شيء يتحرك فيه"),
        ("too long to follow", "المقطع طويل جدًا على التتبع. قسّمه أولًا"),
        ("too small to follow", "المربع صغير جدًا. ارسم مربعًا أكبر حول العنصر"),
        ("nothing to hold on to", "لا تفاصيل كافية هنا للتتبع. حدّد جزءًا أوضح، مثل وجه أو كتابة أو زاوية"),
        ("marked moment must be inside", "انقل خط الوقت إلى داخل المقطع وحدّد العنصر من جديد"),
        ("LUT file is damaged", "ملف الألوان هذا تالف أو ناقص، فلم يتغير شيء"),
        ("LUT is not supported", "هذا النوع من ملفات الألوان غير مدعوم. اختر ملف ‎.cube‎ ثلاثي الأبعاد"),
        ("locked with a password", "هذا الملف محمي بكلمة مرور. احفظ منه نسخة دون كلمة مرور ثم أضفها"),
        ("PDF file is damaged", "ملف PDF هذا تالف أو غير مكتمل"),
        ("PSD file is too large", "ملف PSD كبير جدًا على هذا التطبيق"),
        ("layer of the PSD file is too large", "في ملف PSD طبقة كبيرة جدًا"),
        ("PSD file is damaged", "ملف PSD تالف أو ناقص"),
        ("not a PSD file", "هذا ليس ملف PSD"),
        ("only PSD files in RGB", "ألوان هذا الملف غير مدعومة. احفظه من فوتوشوب بنظام RGB ثم حاول مجددًا"),
        ("only PSD files of 8", "احفظ الملف من فوتوشوب بعمق 8 بت ثم حاول مجددًا"),
        ("SVG file is too large", "ملف SVG كبير جدًا"),
        ("SVG file has no size", "ملف SVG هذا فارغ أو بلا مقاس"),
        ("SVG file is damaged", "ملف SVG تالف أو غير مدعوم"),
        ("PDF file is too large", "ملف PDF كبير جدًا. قسّمه إلى أجزاء"),
        ("a project has at most", "وصل المشروع إلى أكبر عدد من الصفحات"),
        ("file not found", "لم أجد الملف، ربما نُقل أو حُذف"),
        ("ffmpeg installed", "هذه الخطوة تحتاج أدوات الفيديو (ffmpeg). ثبّتها من قسم الوسائط"),
        ("no sound: no output device", "لا توجد سماعات متصلة، سيعمل العرض بلا صوت"),
        ("no sound", "تعذّر تشغيل الصوت"),
        ("has no sound", "لا يوجد صوت في هذا المشروع"),
        ("only a video can be frozen", "التجميد يعمل على الفيديو فقط"),
        ("only a video has sound", "فصل الصوت يعمل على الفيديو فقط"),
        ("only video and audio", "هذه الأداة للفيديو والصوت فقط"),
        ("not a font file", "هذا الملف ليس خطًا صالحًا"),
        ("no sound to listen to", "لا يوجد صوت مسموع هنا. ارفع الصوت أو حدد مقطعًا آخر"),
        ("no speech was heard", "لم أسمع كلامًا واضحًا في هذا الصوت"),
        ("processor is too old", "معالج هذا الجهاز لا يدعم التعرف على الكلام"),
        ("download failed", "انقطع التنزيل. تأكد من الإنترنت وحاول مجددًا، وسيكمل من حيث توقف"),
        ("arrived damaged", "وصل الملف المنزّل تالفًا. حاول مجددًا"),
        ("what should be said", "اكتب النص الذي تريد نطقه أولًا"),
        ("too long to say at once", "النص طويل جدًا. قسّمه إلى أجزاء"),
        ("cannot take out shake", "نسخة ffmpeg على جهازك لا تدعم التثبيت. ثبّت النسخة الكاملة من قسم وسائط"),
        ("the camera moves in this clip", "الكاميرا تتحرك في هذا المقطع. حذف العنصر يعمل عندما تكون الكاميرا ثابتة"),
        ("too large to enlarge", "الناتج أكبر من الحد المسموح. جرّب 2× بدل 4×"),
        ("would take hours to enlarge", "رفع دقة هذا المقطع يأخذ ساعات على جهازك. قصّره أولًا"),
        ("nothing was marked", "لم تحدد شيئًا بعد. مرّر الفرشاة على العنصر أولًا"),
        ("too much is marked", "التحديد يغطي معظم الصورة. اترك جزءًا من الخلفية حول العنصر"),
        ("could not write the video", "تعذّرت كتابة الفيديو الجديد. تأكد من المساحة الفارغة على القرص"),
        ("phones cannot read it", "يجب أن يكون الرمز داكنًا على خلفية فاتحة حتى يقرأه الهاتف"),
        ("a chart has 1 to", "الرسم البياني يحتاج من 1 إلى 200 اسم، ومن 1 إلى 8 أعمدة أرقام"),
        ("a table has 1 to", "الجدول يتسع لـ60 صفًا و20 عمودًا"),
        ("only a picture or video can", "هذه الأداة للصور والفيديو فقط"),
        ("too short", "هذا المقطع قصير جدًا"),
        ("cancelled", "أُلغي التصدير"),
        ("larger than 50", "الصورة أكبر من 50 ميغابكسل"),
        ("no skin was found", "لم تُوجد بشرة ظاهرة هنا. جرّب صورة فيها وجه واضح"),
        ("no usable picture", "لا توجد صورة صالحة في هذا الفيديو"),
        ("no clear beat", "لا يوجد إيقاع واضح في هذا الصوت، فلم يتغير شيء"),
        ("no clip here can end on a beat", "لا توجد ضربات عند هذه اللقطات. ضع الموسيقى فوقها، أو اختر عدد ضربات أقل"),
        ("row is locked", "في هذا الصف مقطع مقفل. افتح قفله أولًا"),
        ("choose a row of videos", "حدد صف فيديو أو صور، لا صف صوت"),
        ("nothing would be left", "لن يبقى شيء من المقطع"),
        ("at most 500 layers", "وصل المشروع إلى حد 500 طبقة"),
        ("colour", "اكتب اللون بهذا الشكل: ‎#ff8800"),
        ("project file is damaged", "ملف المشروع هذا تالف أو ليس من Motion Studio"),
        ("not enough free space", "لا توجد مساحة كافية على القرص. احذف ملفات لا تحتاجها ثم حاول مجددًا"),
        ("cannot read", "تعذّرت قراءة ملف المشروع"),
        ("claude desktop is missing", "لم أجد تطبيق Claude على هذا الجهاز"),
        ("claude settings are damaged", "ملف إعدادات Claude تالف، فلم أغيّر فيه شيئًا"),
        ("not a media file", "هذا الملف ليس فيديو ولا صوتًا"),
    ];
    match known.iter().find(|(part, _)| message.contains(part)) {
        Some((_, arabic)) => arabic.to_string(),
        None => format!("تعذّر التنفيذ: {message}"),
    }
}

/// A layer's name; the automatic ones, such as "Shape 4", in the language of the window.
pub fn layer_name(name: &str) -> String {
    let (kind, number) = name.split_once(' ').unwrap_or((name, ""));
    let arabic = match kind {
        "Rectangle" => "مستطيل",
        "Ellipse" => "دائرة",
        "Shape" => "شكل",
        "Drawing" => "رسم",
        "Text" => "نص",
        "Particles" => "جسيمات",
        "Chart" => "رسم بياني",
        "Table" => "جدول",
        "Code" => "رمز",
        "Wave" => "موجة صوت",
        "Control" => "تحكم",
        "Image" => "صورة",
        "Video" => "فيديو",
        "Audio" => "صوت",
        _ => return name.to_string(),
    };
    if !rtl() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return name.to_string();
    }
    format!("{arabic} {number}").trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_drawn_from_the_right() {
        let drawn = |s| visual(s).concat();
        assert_eq!(drawn("أضف نص جديد"), "جديد نص أضف");
        assert_eq!(drawn("تصدير MP4 الآن"), "الآن MP4 تصدير");
        assert_eq!(drawn("مقاس 1920×1080"), "1920×1080 مقاس");
        // Turned round here, as shaping turns it back.
        assert_eq!(drawn("رقم ١٢٣"), "٣٢١ رقم");
        assert_eq!(drawn("Plain text (1)"), "Plain text (1)");
    }
}
