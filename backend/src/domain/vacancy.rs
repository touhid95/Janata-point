//! Text of the daily vacancy post (UC-30): Bangla digits, taka amounts, floor names, the post
//! caption and the picture headline. Pure and crate-free, so it is also tested on its own:
//! `rustc --edition 2021 --test src/domain/vacancy.rs -o /tmp/vacancy && /tmp/vacancy`

pub const MONTHS_BN: [&str; 12] = [
    "জানুয়ারি", "ফেব্রুয়ারি", "মার্চ", "এপ্রিল", "মে", "জুন", "জুলাই", "আগস্ট", "সেপ্টেম্বর", "অক্টোবর", "নভেম্বর", "ডিসেম্বর",
];

/// "15,000" -> "১৫,০০০" (other characters unchanged).
pub fn bn_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0'..='9' => char::from_u32('০' as u32 + (c as u32 - '0' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// Bangladeshi grouping: 1500000 -> "15,00,000", 15000 -> "15,000".
pub fn group_taka(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let out = if s.len() <= 3 {
        s
    } else {
        let (head, last3) = s.split_at(s.len() - 3);
        let mut parts: Vec<String> = Vec::new();
        let mut h = head.to_string();
        while h.len() > 2 {
            let cut = h.len() - 2;
            parts.insert(0, h[cut..].to_string());
            h.truncate(cut);
        }
        if !h.is_empty() {
            parts.insert(0, h);
        }
        format!("{},{}", parts.join(","), last3)
    };
    if neg { format!("-{out}") } else { out }
}

/// "৳১৫,০০০"
pub fn bn_taka(n: i64) -> String {
    format!("৳{}", bn_digits(&group_taka(n)))
}

/// 0 -> "নিচ তলা", 4 -> "৪ তলা".
pub fn floor_bn(floor: i16) -> String {
    if floor <= 0 { "নিচ তলা".to_string() } else { format!("{} তলা", bn_digits(&floor.to_string())) }
}

/// Locative form used in headlines: "৪ তলায়", "নিচ তলায়".
pub fn floor_bn_at(floor: i16) -> String {
    format!("{}য়", floor_bn(floor))
}

/// `property_type` value -> Bangla word.
pub fn unit_type_bn(t: &str) -> &'static str {
    match t {
        "house" => "বাড়ি",
        "room" => "রুম",
        "sublet" => "সাবলেট",
        "shop" => "দোকান",
        "office" => "অফিস",
        _ => "ফ্ল্যাট",
    }
}

pub fn unit_type_en(t: &str) -> &'static str {
    match t {
        "house" => "House",
        "room" => "Room",
        "sublet" => "Sublet",
        "shop" => "Shop",
        "office" => "Office",
        _ => "Flat",
    }
}

/// `tenant_type` -> who it is for (None for "any").
pub fn tenant_bn(t: &str) -> Option<&'static str> {
    match t {
        "family" => Some("👨‍👩‍👧 শুধু পরিবারের জন্য"),
        "bachelor" => Some("🧑 ব্যাচেলরদের জন্য"),
        _ => None,
    }
}

/// Building facts shared by every unit in a post.
pub struct BuildingInfo<'a> {
    pub name: &'a str,
    pub address: &'a str,
    pub area: Option<&'a str>,
    pub contact_phone: &'a str,
}

/// One vacant unit. Amounts are whole taka.
pub struct UnitInfo<'a> {
    pub label: &'a str,
    pub floor: i16,
    pub unit_type: &'a str,
    pub tenant_type: &'a str,
    pub bedrooms: i16,
    pub bathrooms: i16,
    pub size_sqft: Option<i32>,
    pub monthly_rent: Option<i64>,
    pub daily_rent: Option<i64>,
    pub advance: i64,
    /// (day, month) when the unit is free only from a later date; None = free now.
    pub available_from: Option<(u32, u32)>,
    pub description: Option<&'a str>,
}

pub struct PostOptions<'a> {
    pub footer: &'a str,
    pub hashtags: &'a str,
    /// false = day rates are left out of posts.
    pub include_daily: bool,
}

impl UnitInfo<'_> {
    fn daily(&self, o: &PostOptions) -> Option<i64> {
        if o.include_daily { self.daily_rent } else { None }
    }

    fn when_bn(&self) -> String {
        match self.available_from {
            Some((d, m)) if (1..=12).contains(&m) => format!("{} {} থেকে", bn_digits(&d.to_string()), MONTHS_BN[(m - 1) as usize]),
            _ => "এখনই".to_string(),
        }
    }

    /// "৩ বেডরুম · ২ বাথরুম · ১২০০ বর্গফুট" (parts that are 0/unknown are left out).
    fn size_line(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.bedrooms > 0 {
            parts.push(format!("{} বেডরুম", bn_digits(&self.bedrooms.to_string())));
        }
        if self.bathrooms > 0 {
            parts.push(format!("{} বাথরুম", bn_digits(&self.bathrooms.to_string())));
        }
        if let Some(s) = self.size_sqft {
            parts.push(format!("{} বর্গফুট", bn_digits(&s.to_string())));
        }
        if parts.is_empty() { None } else { Some(parts.join(" · ")) }
    }

    /// Short line for a building post: "৪ তলা, ফ্ল্যাট 4A — ৩ বেডরুম — ৳১৫,০০০/মাস — এখনই"
    fn short_line(&self, o: &PostOptions) -> String {
        let mut parts = vec![format!("{}, {} {}", floor_bn(self.floor), unit_type_bn(self.unit_type), self.label)];
        if self.bedrooms > 0 {
            parts.push(format!("{} বেডরুম", bn_digits(&self.bedrooms.to_string())));
        }
        let mut price = Vec::new();
        if let Some(m) = self.monthly_rent {
            let adv = if self.advance > 0 { format!(" (অগ্রিম {})", bn_taka(self.advance)) } else { String::new() };
            price.push(format!("{}/মাস{adv}", bn_taka(m)));
        }
        if let Some(d) = self.daily(o) {
            price.push(format!("{}/দিন", bn_taka(d)));
        }
        if !price.is_empty() {
            parts.push(price.join(" বা "));
        }
        parts.push(self.when_bn());
        format!("• {}", parts.join(" — "))
    }
}

fn place(b: &BuildingInfo) -> String {
    match b.area.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) if !b.address.trim().is_empty() => format!("{}, {a}", b.address.trim()),
        Some(a) => a.to_string(),
        None => b.address.trim().to_string(),
    }
}

fn tail(out: &mut Vec<String>, b: &BuildingInfo, o: &PostOptions) {
    if !b.contact_phone.trim().is_empty() {
        out.push(format!("📞 যোগাযোগ: {}", bn_digits(b.contact_phone.trim())));
    }
    if !o.footer.trim().is_empty() {
        out.push(o.footer.trim().to_string());
    }
    if !o.hashtags.trim().is_empty() {
        out.push(String::new());
        out.push(o.hashtags.trim().to_string());
    }
}

/// The caption for one vacant unit.
pub fn unit_caption(b: &BuildingInfo, u: &UnitInfo, o: &PostOptions) -> String {
    let kind = unit_type_bn(u.unit_type);
    let daily_only = u.monthly_rent.is_none();
    let mut out = vec![if daily_only {
        format!("🛎️ দৈনিক ভাড়ায় {kind} খালি আছে")
    } else {
        format!("🏠 টু-লেট — {kind} ভাড়া হবে")
    }];
    out.push(format!("🏢 {} — {}, {kind} {}", b.name.trim(), floor_bn(u.floor), u.label));
    let p = place(b);
    if !p.is_empty() {
        out.push(format!("📍 {p}"));
    }
    if let Some(s) = u.size_line() {
        out.push(format!("🛏️ {s}"));
    }
    if let Some(m) = u.monthly_rent {
        out.push(format!("💰 মাসিক ভাড়া: {}", bn_taka(m)));
        if u.advance > 0 {
            out.push(format!("💵 অগ্রিম: {}", bn_taka(u.advance)));
        }
    }
    if let Some(d) = u.daily(o) {
        out.push(format!("🗓️ দৈনিক ভাড়া: {}/দিন", bn_taka(d)));
    }
    if let Some(t) = tenant_bn(u.tenant_type) {
        out.push(t.to_string());
    }
    out.push(format!("📅 উঠতে পারবেন: {}", u.when_bn()));
    if let Some(d) = u.description.map(str::trim).filter(|d| !d.is_empty()) {
        out.push(String::new());
        out.push(d.to_string());
    }
    out.push(String::new());
    tail(&mut out, b, o);
    out.join("\n")
}

/// One caption listing every vacant unit of a building.
pub fn building_caption(b: &BuildingInfo, units: &[UnitInfo], o: &PostOptions) -> String {
    let mut out = vec![format!("🏠 টু-লেট — {}", b.name.trim())];
    let p = place(b);
    if !p.is_empty() {
        out.push(format!("📍 {p}"));
    }
    out.push(format!("এখন খালি আছে ({}টি):", bn_digits(&units.len().to_string())));
    out.push(String::new());
    for u in units {
        out.push(u.short_line(o));
    }
    out.push(String::new());
    tail(&mut out, b, o);
    out.join("\n")
}

/// Text for the post picture (scripts/render-post.sh): (badge, Bangla headline with "|" line
/// breaks, English line). Only generated words go in, plus the label filtered to ASCII without
/// "|"; the English line stays ASCII because the English font has no Bangla.
pub fn image_text(units: &[UnitInfo], o: &PostOptions) -> (String, String, String) {
    match units {
        [u] => {
            let kind = unit_type_bn(u.unit_type);
            let (badge, price_bn, price_en) = match (u.monthly_rent, u.daily(o)) {
                (Some(m), _) => ("টু-লেট", format!("{}/মাস", bn_taka(m)), format!("Tk {}/month", group_taka(m))),
                (None, Some(d)) => ("দৈনিক ভাড়া", format!("{}/দিন", bn_taka(d)), format!("Tk {}/day", group_taka(d))),
                (None, None) => ("টু-লেট", String::new(), String::new()),
            };
            let head = format!("{} {kind} খালি", floor_bn_at(u.floor));
            let hbn = if price_bn.is_empty() { head } else { format!("{head}|{price_bn}") };
            let ascii_label: String = u.label.chars().filter(|c| c.is_ascii() && *c != '|').collect();
            let mut en = format!("To-Let · {} {}", unit_type_en(u.unit_type), ascii_label.trim());
            if !price_en.is_empty() {
                en.push_str(&format!(" · {price_en}"));
            }
            (badge.to_string(), hbn, en)
        }
        _ => {
            let n = units.len();
            let min_m = units.iter().filter_map(|u| u.monthly_rent).min();
            let min_d = units.iter().filter_map(|u| u.daily(o)).min();
            let kinds: Vec<&str> = units.iter().map(|u| unit_type_bn(u.unit_type)).collect();
            let kind = if kinds.iter().all(|k| *k == kinds[0]) { kinds.first().copied().unwrap_or("ফ্ল্যাট") } else { "ইউনিট" };
            let head = format!("{}টি {kind} খালি", bn_digits(&n.to_string()));
            let (price_bn, price_en) = match (min_m, min_d) {
                (Some(m), _) => (format!("{}/মাস থেকে", bn_taka(m)), format!(" · from Tk {}/month", group_taka(m))),
                (None, Some(d)) => (format!("{}/দিন থেকে", bn_taka(d)), format!(" · from Tk {}/day", group_taka(d))),
                (None, None) => (String::new(), String::new()),
            };
            let hbn = if price_bn.is_empty() { head } else { format!("{head}|{price_bn}") };
            ("টু-লেট".to_string(), hbn, format!("To-Let · {n} available{price_en}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b() -> BuildingInfo<'static> {
        BuildingInfo { name: "রহমান ভিলা", address: "১২ কলেজ রোড", area: Some("কলেজপাড়া"), contact_phone: "01711000000" }
    }

    fn flat() -> UnitInfo<'static> {
        UnitInfo {
            label: "4A",
            floor: 4,
            unit_type: "flat",
            tenant_type: "family",
            bedrooms: 3,
            bathrooms: 2,
            size_sqft: Some(1200),
            monthly_rent: Some(15000),
            daily_rent: None,
            advance: 30000,
            available_from: None,
            description: None,
        }
    }

    fn room() -> UnitInfo<'static> {
        UnitInfo {
            label: "G1",
            floor: 0,
            unit_type: "room",
            tenant_type: "any",
            bedrooms: 1,
            bathrooms: 1,
            size_sqft: None,
            monthly_rent: None,
            daily_rent: Some(800),
            advance: 0,
            available_from: Some((1, 1)),
            description: Some("এসি রুম"),
        }
    }

    const OPT: PostOptions<'static> = PostOptions { footer: "জনতা সার্ভিস পয়েন্ট", hashtags: "#বাসা_ভাড়া", include_daily: true };

    #[test]
    fn digits_and_money() {
        assert_eq!(bn_digits("4A-2026"), "৪A-২০২৬");
        assert_eq!(group_taka(0), "0");
        assert_eq!(group_taka(800), "800");
        assert_eq!(group_taka(15000), "15,000");
        assert_eq!(group_taka(150000), "1,50,000");
        assert_eq!(group_taka(1500000), "15,00,000");
        assert_eq!(group_taka(-2500), "-2,500");
        assert_eq!(bn_taka(15000), "৳১৫,০০০");
    }

    #[test]
    fn floors() {
        assert_eq!(floor_bn(0), "নিচ তলা");
        assert_eq!(floor_bn(4), "৪ তলা");
        assert_eq!(floor_bn(12), "১২ তলা");
        assert_eq!(floor_bn_at(4), "৪ তলায়");
    }

    #[test]
    fn unit_post() {
        let c = unit_caption(&b(), &flat(), &OPT);
        assert!(c.starts_with("🏠 টু-লেট — ফ্ল্যাট ভাড়া হবে"));
        assert!(c.contains("রহমান ভিলা — ৪ তলা, ফ্ল্যাট 4A"));
        assert!(c.contains("📍 ১২ কলেজ রোড, কলেজপাড়া"));
        assert!(c.contains("৩ বেডরুম · ২ বাথরুম · ১২০০ বর্গফুট"));
        assert!(c.contains("💰 মাসিক ভাড়া: ৳১৫,০০০"));
        assert!(c.contains("💵 অগ্রিম: ৳৩০,০০০"));
        assert!(c.contains("শুধু পরিবারের জন্য"));
        assert!(c.contains("📅 উঠতে পারবেন: এখনই"));
        assert!(c.contains("📞 যোগাযোগ: ০১৭১১০০০০০০"));
        assert!(c.ends_with("#বাসা_ভাড়া"));
        assert!(!c.contains("দৈনিক"));
    }

    #[test]
    fn daily_room_post() {
        let c = unit_caption(&b(), &room(), &OPT);
        assert!(c.starts_with("🛎️ দৈনিক ভাড়ায় রুম খালি আছে"));
        assert!(c.contains("নিচ তলা, রুম G1"));
        assert!(c.contains("🗓️ দৈনিক ভাড়া: ৳৮০০/দিন"));
        assert!(c.contains("১ জানুয়ারি থেকে"));
        assert!(c.contains("এসি রুম"));
        assert!(!c.contains("মাসিক"));
        // Day rates switched off: no price line at all for a day-only room.
        let off = PostOptions { include_daily: false, ..OPT };
        assert!(!unit_caption(&b(), &room(), &off).contains("৳৮০০"));
    }

    #[test]
    fn building_post() {
        let c = building_caption(&b(), &[flat(), room()], &OPT);
        assert!(c.starts_with("🏠 টু-লেট — রহমান ভিলা"));
        assert!(c.contains("এখন খালি আছে (২টি):"));
        assert!(c.contains("• ৪ তলা, ফ্ল্যাট 4A — ৩ বেডরুম — ৳১৫,০০০/মাস (অগ্রিম ৳৩০,০০০) — এখনই"));
        assert!(c.contains("• নিচ তলা, রুম G1 — ১ বেডরুম — ৳৮০০/দিন — ১ জানুয়ারি থেকে"));
    }

    #[test]
    fn picture_text() {
        let (badge, hbn, hen) = image_text(&[flat()], &OPT);
        assert_eq!(badge, "টু-লেট");
        assert_eq!(hbn, "৪ তলায় ফ্ল্যাট খালি|৳১৫,০০০/মাস");
        assert_eq!(hen, "To-Let · Flat 4A · Tk 15,000/month");
        let (badge, hbn, _) = image_text(&[room()], &OPT);
        assert_eq!(badge, "দৈনিক ভাড়া");
        assert_eq!(hbn, "নিচ তলায় রুম খালি|৳৮০০/দিন");
        let (_, hbn, hen) = image_text(&[flat(), room()], &OPT);
        assert_eq!(hbn, "২টি ইউনিট খালি|৳১৫,০০০/মাস থেকে");
        assert_eq!(hen, "To-Let · 2 available · from Tk 15,000/month");
    }
}
