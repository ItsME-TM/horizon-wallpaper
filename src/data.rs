//! The two feeds, as StockPulse and Flow State send them. Every field has a default, so a feed that is older
//! or newer than this app still loads.
use serde::Deserialize;

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Market {
    pub live: bool,
    pub index: Option<Index>,
    pub breadth: Breadth,
    pub rising: Vec<Mover>,
    pub falling: Vec<Mover>,
    pub mine: Vec<Holding>,
    pub mine_change_pct: Option<f64>,
    pub world: Vec<Price>,
    pub sectors: Vec<Sector>,
    pub links: Vec<Link>,
    pub mood: Option<String>,
    pub foreign_buying: Option<bool>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Index {
    pub value: f64,
    pub change_pct: Option<f64>,
    pub history: Vec<f64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Breadth {
    pub rising: u32,
    pub falling: u32,
    pub unchanged: u32,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Mover {
    pub symbol: String,
    pub change_pct: f64,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Holding {
    pub symbol: String,
    pub signal: Option<String>,
    pub change_pct: Option<f64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Price {
    pub name: String,
    #[serde(rename = "change1dPct")]
    pub change_1d: Option<f64>,
    #[serde(rename = "change20dPct")]
    pub change_20d: Option<f64>,
    pub history: Vec<f64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Sector {
    pub name: String,
    pub change_pct: Option<f64>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Link {
    pub from: String,
    pub to: String,
    /// 1 helps, -1 hurts.
    pub effect: i32,
    /// 1 to 3.
    pub strength: i32,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Life {
    pub tasks: Vec<Task>,
    pub tasks_done: u32,
    pub tasks_total: u32,
    pub overdue: u32,
    pub tomorrow: Vec<String>,
    pub focus_today: u32,
    pub focus_days: Vec<f64>,
    pub training: Training,
    /// None when Flow State doesn't send it.
    pub body: Option<Body>,
    pub games: Games,
    pub free_games: u32,
    pub books: Books,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Task {
    pub title: String,
    /// "HH:mm", or none for any time today.
    pub time: Option<String>,
    pub minutes: Option<u32>,
    pub done: bool,
}

impl Task {
    /// Minutes since midnight.
    pub fn start(&self) -> Option<u32> {
        let (hours, minutes) = self.time.as_deref()?.split_once(':')?;
        let (hours, minutes) = (hours.parse::<u32>().ok()?, minutes.parse::<u32>().ok()?);
        (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Training {
    pub streak: u32,
    pub kcal_today: u32,
    pub minutes_today: u32,
    pub rounds_today: u32,
    /// Monday to Sunday; none for days still to come.
    pub week: Vec<Option<u32>>,
    pub weeks: Vec<f64>,
}

/// From the phone and the band. None where no number has arrived, which isn't the same as 0.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Body {
    pub steps_today: Option<u32>,
    /// The day's average, in beats a minute.
    pub heart_today: Option<u32>,
    /// Monday to Sunday.
    pub steps_week: Vec<Option<u32>>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Games {
    pub playing: u32,
    pub finished: u32,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Books {
    pub reading: Option<String>,
    pub finished_this_year: u32,
}

pub fn sample_market() -> Market {
    serde_json::from_str(include_str!("../assets/sample-market.json")).expect("the bundled sample is valid")
}

pub fn sample_life() -> Life {
    serde_json::from_str(include_str!("../assets/sample-life.json")).expect("the bundled sample is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_load() {
        assert_eq!(sample_market().rising.len(), 10);
        assert_eq!(sample_market().world[0].change_20d, Some(-8.2));
        assert_eq!(sample_life().training.week.len(), 7);
    }

    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let market: Market = serde_json::from_str(r#"{"version":9,"new":[1],"index":null}"#).unwrap();
        assert!(market.index.is_none());
    }

    #[test]
    fn steps_and_heart_rate_can_be_missing() {
        let load = |json: &str| serde_json::from_str::<Life>(json).unwrap().body;
        assert!(load("{}").is_none());
        assert!(load(r#"{"body":null}"#).is_none());
        let body = load(r#"{"body":{"stepsToday":941,"heartToday":null,"stepsWeek":[7370,null]}}"#).unwrap();
        assert_eq!((body.steps_today, body.heart_today), (Some(941), None));
        assert_eq!(body.steps_week, [Some(7370), None]);
    }

    #[test]
    fn task_times() {
        let at = |time: &str| Task { time: Some(time.into()), ..Default::default() }.start();
        assert_eq!(at("08:30"), Some(510));
        assert_eq!(at("99:00"), None);
        assert_eq!(at("soon"), None);
    }
}
