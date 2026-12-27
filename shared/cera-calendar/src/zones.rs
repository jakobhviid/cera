//! A time zone as Proton takes it. Proton refuses some IANA names it does not keep ("The time zone is not supported",
//! code 2011): `Etc/UTC`, which a Linux system with no zone chosen has, the `Etc/GMT±n` zones and the old POSIX
//! names. Proton's web calendar sends each as the zone Proton keeps for it (`unsupportedTimezoneLinks`, WebClients,
//! GPL-3.0, `packages/shared/lib/date/timezoneDatabase.ts`, with the names `timezone-support` resolves to `Etc/UTC`),
//! and so does Cera. Only what is asked of Proton changes: the person's zone still places the times shown.

/// The zone Proton keeps for `name`: `name` itself unless Proton refuses it.
pub fn proton_zone(name: &str) -> &str {
    match name {
        "Etc/UTC" | "Etc/UCT" | "Etc/Universal" | "Etc/Zulu" | "UCT" | "Universal" | "Zulu" | "Etc/GMT" | "Etc/GMT0"
        | "Etc/GMT+0" | "Etc/GMT-0" | "Etc/Greenwich" | "GMT" | "GMT0" | "GMT+0" | "GMT-0" | "Greenwich" => "UTC",
        "America/Indiana/Indianapolis" | "America/Fort_Wayne" | "EST" | "EST5EDT" => "America/New_York",
        "America/Coyhaique" => "America/Punta_Arenas",
        "America/Godthab" => "Atlantic/Stanley",
        "Asia/Singapore" => "Asia/Shanghai",
        "Asia/Rangoon" | "Asia/Yangon" => "Indian/Cocos",
        "Pacific/Funafuti" | "Pacific/Wake" | "Pacific/Wallis" => "Asia/Kamchatka",
        "Pacific/Enderbury" | "Pacific/Kanton" => "Pacific/Fakaofo",
        "CET" | "MET" | "MST" => "Europe/Paris",
        "CST6CDT" => "America/Chicago",
        "EET" => "Europe/Istanbul",
        "Etc/GMT+1" => "Atlantic/Cape_Verde",
        "Etc/GMT+10" => "Pacific/Tahiti",
        "Etc/GMT+11" | "Etc/GMT+12" => "Pacific/Niue",
        "Etc/GMT+2" => "America/Noronha",
        "Etc/GMT+3" => "America/Sao_Paulo",
        "Etc/GMT+4" => "America/Caracas",
        "Etc/GMT+5" => "America/Lima",
        "Etc/GMT+6" => "America/Managua",
        "Etc/GMT+7" => "America/Phoenix",
        "Etc/GMT+8" => "Pacific/Pitcairn",
        "Etc/GMT+9" => "Pacific/Gambier",
        "Etc/GMT-1" => "Europe/Paris",
        "Etc/GMT-10" => "Australia/Brisbane",
        "Etc/GMT-11" => "Australia/Sydney",
        "Etc/GMT-12" => "Pacific/Auckland",
        "Etc/GMT-13" => "Pacific/Fakaofo",
        "Etc/GMT-14" => "Pacific/Kiritimati",
        "Etc/GMT-2" => "Africa/Cairo",
        "Etc/GMT-3" => "Asia/Baghdad",
        "Etc/GMT-4" => "Asia/Dubai",
        "Etc/GMT-5" => "Asia/Tashkent",
        "Etc/GMT-6" => "Asia/Dhaka",
        "Etc/GMT-7" => "Asia/Jakarta",
        "Etc/GMT-8" => "Asia/Shanghai",
        "Etc/GMT-9" => "Asia/Tokyo",
        "HST" => "Pacific/Honolulu",
        "MST7MDT" => "America/Denver",
        "PST8PDT" => "America/Los_Angeles",
        "WET" => "Europe/Lisbon",
        "America/Ciudad_Juarez" => "America/Ojinaga",
        "America/Nuuk" => "America/Scoresbysund",
        "Europe/Kyiv" => "Europe/Kiev",
        "Australia/Currie" => "Australia/Hobart",
        other => other,
    }
}

/// The zones a person is offered to choose from: those Proton keeps, by name, sorted.
pub fn offered() -> Vec<String> {
    let mut names: Vec<String> = jiff::tz::db()
        .available()
        .map(|name| name.as_str().to_owned())
        .filter(|name| name.contains('/') && !name.starts_with("Etc/") && proton_zone(name) == name)
        .collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_proton_refuses_is_sent_as_the_one_it_keeps() {
        assert_eq!(proton_zone("Etc/UTC"), "UTC", "a Linux system with no zone chosen");
        assert_eq!(proton_zone("Europe/Kyiv"), "Europe/Kiev");
        assert_eq!(proton_zone("Etc/GMT-1"), "Europe/Paris");
        assert_eq!(proton_zone("Europe/Copenhagen"), "Europe/Copenhagen", "one Proton keeps is sent as it is");
    }
}
