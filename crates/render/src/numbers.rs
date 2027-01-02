//! Numbers as Arabic words, for reading aloud.

const SMALL: [&str; 20] = [
    "صفر",
    "واحد",
    "اثنان",
    "ثلاثة",
    "أربعة",
    "خمسة",
    "ستة",
    "سبعة",
    "ثمانية",
    "تسعة",
    "عشرة",
    "أحد عشر",
    "اثنا عشر",
    "ثلاثة عشر",
    "أربعة عشر",
    "خمسة عشر",
    "ستة عشر",
    "سبعة عشر",
    "ثمانية عشر",
    "تسعة عشر",
];
const TENS: [&str; 8] = ["عشرون", "ثلاثون", "أربعون", "خمسون", "ستون", "سبعون", "ثمانون", "تسعون"];
const HUNDREDS: [&str; 9] = ["مئة", "مئتان", "ثلاثمئة", "أربعمئة", "خمسمئة", "ستمئة", "سبعمئة", "ثمانمئة", "تسعمئة"];
/// One, two, and three to ten of each.
const LARGE: [(u64, [&str; 3]); 3] = [
    (1_000_000_000, ["مليار", "ملياران", "مليارات"]),
    (1_000_000, ["مليون", "مليونان", "ملايين"]),
    (1000, ["ألف", "ألفان", "آلاف"]),
];

fn words(mut n: u64) -> String {
    if n == 0 {
        return SMALL[0].into();
    }
    let mut out: Vec<String> = Vec::new();
    for (size, [one, two, few]) in LARGE {
        let count = n / size;
        n %= size;
        match count {
            0 => {}
            1 => out.push(one.into()),
            2 => out.push(two.into()),
            3..=10 => out.push(format!("{} {few}", words(count))),
            _ => out.push(format!("{} {one}", words(count))),
        }
    }
    if n >= 100 {
        out.push(HUNDREDS[n as usize / 100 - 1].into());
        n %= 100;
    }
    if n >= 20 {
        if n % 10 > 0 {
            out.push(SMALL[n as usize % 10].into());
        }
        out.push(TENS[n as usize / 10 - 2].into());
    } else if n > 0 {
        out.push(SMALL[n as usize].into());
    }
    out.join(" و")
}

/// The digits of a text as the ones used in English.
pub fn latin(text: &str) -> String {
    let digit = |c: char, zero: char| char::from(b'0' + (c as u32 - zero as u32) as u8);
    text.chars()
        .map(|c| match c {
            '٠'..='٩' => digit(c, '٠'),
            '۰'..='۹' => digit(c, '۰'),
            '٪' => '%',
            '٫' => '.',
            '٬' => ',',
            c => c,
        })
        .collect()
}

/// An Arabic text with its numbers written out.
pub fn spell(text: &str) -> String {
    let text: Vec<char> = latin(text).chars().collect();
    let digits = |from: usize| text[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        let mut count = digits(i);
        if count == 0 {
            out.push(text[i]);
            i += 1;
            continue;
        }
        if out.ends_with(|c: char| c.is_alphabetic() && !"وبلكف".contains(c)) {
            out.push(' ');
        }
        let mut number: String = text[i..i + count].iter().collect();
        i += count;
        // 1,250,000
        while number.len() <= 9 && count <= 3 && text.get(i) == Some(&',') && digits(i + 1) == 3 {
            number.extend(&text[i + 1..i + 4]);
            (i, count) = (i + 4, 3);
        }
        let single = |s: &str| s.bytes().map(|b| SMALL[(b - b'0') as usize]).collect::<Vec<_>>().join(" ");
        let say = |s: &str| match s.parse() {
            // Telephone numbers and the like.
            Ok(n) if s.len() <= 12 && (s.len() == 1 || !s.starts_with('0')) => words(n),
            _ => single(s),
        };
        out += &say(&number);
        if text.get(i) == Some(&'.') && digits(i + 1) > 0 {
            let part = digits(i + 1);
            let part: String = text[i + 1..i + 1 + part].iter().collect();
            i += 1 + part.len();
            out += " فاصلة ";
            out += &say(&part);
        }
        if text.get(i) == Some(&'%') {
            i += 1;
            out += " بالمئة";
        }
        if text.get(i).is_some_and(|c| c.is_alphabetic()) {
            out.push(' ');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_become_words() {
        for (text, said) in [
            ("اشتريت 15 كتابا", "اشتريت خمسة عشر كتابا"),
            ("عام ٢٠٢٤.", "عام ألفان وأربعة وعشرون."),
            ("0 و 7 و 110", "صفر و سبعة و مئة وعشرة"),
            ("3000 و11000", "ثلاثة آلاف وأحد عشر ألف"),
            ("1,250,000", "مليون ومئتان وخمسون ألف"),
            ("خصم 50%", "خصم خمسون بالمئة"),
            ("3.5 كم", "ثلاثة فاصلة خمسة كم"),
            ("هاتف 0551", "هاتف صفر خمسة خمسة واحد"),
            ("1, 2", "واحد, اثنان"),
            ("بلا أرقام", "بلا أرقام"),
        ] {
            assert_eq!(spell(text), said);
        }
        assert_eq!(latin("١٥٪"), "15%");
        assert!(spell(&"9".repeat(40)).starts_with("تسعة تسعة"));
    }
}
