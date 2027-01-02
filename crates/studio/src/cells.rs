//! The numbers of a chart and the words of a table as rows of cells, typed by hand or copied from Excel.
use studio_core::*;

pub type Cells = Vec<Vec<String>>;

/// Most rows and columns with their names.
pub fn limits(content: &Content) -> (usize, usize) {
    match content {
        Content::Chart(_) => (201, 9),
        _ => (60, 20),
    }
}

/// A number as people write it: with other digits, thousands apart, a currency or a percent sign.
pub fn read(s: &str) -> Option<f64> {
    let mut plain = String::new();
    for c in s.trim().chars() {
        match c {
            '٠'..='٩' => plain.push(char::from(b'0' + (c as u32 - '٠' as u32) as u8)),
            '۰'..='۹' => plain.push(char::from(b'0' + (c as u32 - '۰' as u32) as u8)),
            '٫' => plain.push('.'),
            '٬' | '\u{a0}' | '\u{202f}' | ' ' | '\'' | '\u{200e}' | '\u{200f}' | '\u{61c}' => {}
            '−' | '–' => plain.push('-'),
            c => plain.push(c),
        }
    }
    let begin = plain.find(|c: char| c.is_ascii_digit())?;
    let end = plain.rfind(|c: char| c.is_ascii_digit())? + 1;
    let mut number = plain[begin..end].to_string();
    let (before, after) = (&plain[..begin], &plain[end..]);
    // A currency may stand on either side, but not a sentence.
    if before.chars().count() > 5 || after.chars().count() > 5 {
        return None;
    }
    let small = before.ends_with('.');
    let negative = before.contains('-') || (before.contains('(') && after.contains(')'));
    let commas = number.matches(',').count();
    let last = number.rfind(',').map(|i| number.len() - i - 1);
    if commas == 1 && !number.contains('.') && last != Some(3) {
        // 12,5 is twelve and a half in many countries.
        number = number.replace(',', ".");
    } else if commas > 0 && number.rfind('.').is_some_and(|p| Some(p) < number.rfind(',')) {
        // 1.234,5
        number = number.replace('.', "").replace(',', ".");
    } else {
        number = number.replace(',', "");
    }
    let v: f64 = if small { format!("0.{number}") } else { number }.parse().ok()?;
    (v.abs() < 1e15).then_some(if negative { -v } else { v })
}

fn write(v: f64) -> String {
    format!("{v}")
}

pub fn of(content: &Content) -> Cells {
    match content {
        Content::Chart(c) => {
            let head = std::iter::once(String::new()).chain(c.series.iter().map(|s| s.name.clone())).collect();
            let row = |(i, name): (usize, &String)| {
                let values = c.series.iter().map(|s| write(s.values.get(i).copied().unwrap_or(0.0)));
                std::iter::once(name.clone()).chain(values).collect()
            };
            std::iter::once(head).chain(c.names.iter().enumerate().map(row)).collect()
        }
        Content::Table(c) => square(c.rows.clone()),
        _ => Vec::new(),
    }
}

/// The same content with these cells.
pub fn put(content: &Content, cells: &Cells) -> Content {
    let mut out = content.clone();
    match &mut out {
        Content::Chart(c) => {
            let (head, rows) = cells.split_first().map_or((&[][..], &[][..]), |(h, r)| (&h[..], r));
            c.names = rows.iter().map(|r| r.first().cloned().unwrap_or_default()).collect();
            c.series = (1..head.len())
                .map(|k| Series {
                    name: head[k].clone(),
                    values: rows.iter().map(|r| r.get(k).and_then(|v| read(v)).unwrap_or(0.0)).collect(),
                })
                .collect();
        }
        Content::Table(c) => c.rows.clone_from(cells),
        _ => {}
    }
    out
}

/// Rows of the same length, at least one cell.
fn square(mut cells: Cells) -> Cells {
    let wide = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
    cells.iter_mut().for_each(|r| r.resize(wide, String::new()));
    if cells.is_empty() {
        cells.push(vec![String::new()]);
    }
    cells
}

/// What was copied from a sheet, or the text of a .csv file.
pub fn split(text: &str) -> Cells {
    let text = text.trim_start_matches('\u{feff}').trim_end_matches(['\r', '\n']);
    let first = text.lines().next().unwrap_or("");
    let between = if text.contains('\t') {
        '\t'
    } else if first.contains(';') {
        ';'
    } else {
        ','
    };
    let mut cells: Cells = vec![Vec::new()];
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().filter(|c| *c != '\r').peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            '\n' if quoted => cell.push(' '),
            c if !quoted && (c == between || c == '\n') => {
                let done = std::mem::take(&mut cell).trim().to_string();
                if let Some(row) = cells.last_mut() {
                    row.push(done);
                }
                if c == '\n' {
                    cells.push(Vec::new());
                }
            }
            c => cell.push(c),
        }
    }
    if let Some(row) = cells.last_mut() {
        row.push(cell.trim().to_string());
    }
    cells.retain(|r| r.iter().any(|c| !c.is_empty()));
    square(cells)
}

/// Makes what was copied fit the content: a chart needs names above and at the side. Gives true if some was left out.
pub fn shape(content: &Content, mut cells: Cells) -> (Cells, bool) {
    if matches!(content, Content::Chart(_)) {
        let numbers = |r: &Vec<String>| r.iter().skip(1).any(|c| read(c).is_some());
        if cells[0].len() == 1 {
            // Only numbers, or only names.
            let one = |(i, r): (usize, &mut Vec<String>)| {
                let name = if read(&r[0]).is_some() { (i + 1).to_string() } else { std::mem::take(&mut r[0]) };
                r.insert(0, name);
            };
            cells.iter_mut().enumerate().for_each(one);
        }
        // Years above a chart are names too, when the corner is empty.
        let named = cells.len() > 1 && (!numbers(&cells[0]) || cells[0][0].is_empty());
        if !named {
            cells.insert(0, vec![String::new(); cells[0].len()]);
        }
    }
    let (rows, columns) = limits(content);
    let cut = cells.len() > rows || cells[0].len() > columns;
    cells.truncate(rows);
    cells.iter_mut().for_each(|r| r.truncate(columns));
    let long = |c: &mut String| {
        if c.len() > 300 {
            *c = c.chars().take(70).collect();
        }
    };
    cells.iter_mut().flatten().for_each(long);
    (cells, cut)
}

/// Writes what was copied over the cells from this one on.
pub fn over(cells: &mut Cells, with: Cells, (row, column): (usize, usize), (rows, columns): (usize, usize)) {
    for (i, new) in with.into_iter().enumerate().take_while(|(i, _)| row + i < rows) {
        for (k, word) in new.into_iter().enumerate().take_while(|(k, _)| column + k < columns) {
            if cells.len() <= row + i {
                cells.resize(row + i + 1, Vec::new());
            }
            let line = &mut cells[row + i];
            if line.len() <= column + k {
                line.resize(column + k + 1, String::new());
            }
            line[column + k] = word;
        }
    }
    *cells = square(std::mem::take(cells));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_people_write_them() {
        let all = [
            ("12", 12.0),
            ("1,850.5", 1850.5),
            ("1.234,5", 1234.5),
            ("12,5", 12.5),
            ("1,234", 1234.0),
            ("1,234,567", 1234567.0),
            ("٢٬٤٠٠٫٥", 2400.5),
            ("-3", -3.0),
            ("−3", -3.0),
            ("(42)", -42.0),
            ("$ 1 200", 1200.0),
            ("90%", 90.0),
            ("٪٢٥", 25.0),
            ("150 ر.س", 150.0),
            (".5", 0.5),
        ];
        for (s, v) in all {
            assert_eq!(read(s), Some(v), "{s}");
        }
        for s in ["", "-", "قهوة", "the year 2024 was good"] {
            assert_eq!(read(s), None, "{s}");
        }
    }

    #[test]
    fn a_sheet_becomes_a_chart_and_comes_back() {
        let chart = Content::Chart(Chart::default());
        let (cells, cut) = shape(&chart, split("\tSales\tCost\r\nJan\t1,200\t800\r\nFeb\t\"1,850.5\"\t950\r\n"));
        assert!(!cut);
        let made = put(&chart, &cells);
        let Content::Chart(c) = &made else { panic!() };
        assert_eq!(c.names, ["Jan", "Feb"]);
        assert_eq!((c.series[0].name.as_str(), &c.series[0].values), ("Sales", &vec![1200.0, 1850.5]));
        assert_eq!(c.series[1].values, [800.0, 950.0]);
        assert_eq!(put(&made, &of(&made)), made);
        // Without names above, then without names at all.
        let (cells, _) = shape(&chart, split("a,1\nb,2"));
        assert_eq!(cells, [["", ""], ["a", "1"], ["b", "2"]]);
        let (cells, _) = shape(&chart, split("5\n6"));
        assert_eq!(cells, [["", ""], ["1", "5"], ["2", "6"]]);
        let (cells, _) = shape(&chart, split("\t2023\t2024\nA\t1\t2"));
        assert_eq!(cells[0], ["", "2023", "2024"]);
        let long = (0..500).map(|i| format!("n{i}\t{i}\n")).collect::<String>();
        let (cells, cut) = shape(&chart, split(&long));
        assert!(cut && cells.len() == 201);
    }

    #[test]
    fn cells_are_written_over_others() {
        let mut cells = vec![vec!["a".to_string()]];
        over(&mut cells, split("1\t2\n3\t4"), (1, 1), (3, 3));
        assert_eq!(cells, [["a", "", ""], ["", "1", "2"], ["", "3", "4"]]);
        over(&mut cells, split("x\ty\nz\tw"), (2, 2), (3, 3));
        assert_eq!(cells[2], ["", "3", "x"]);
    }
}
