pub fn has_mastery(weapon_name: &str) -> bool {
    let name = weapon_name.to_lowercase();
    matches!(
        name.as_str(),
        "battleaxe"
            | "blowgun"
            | "club"
            | "dagger"
            | "dart"
            | "flail"
            | "glaive"
            | "greataxe"
            | "greatsword"
            | "halberd"
            | "handaxe"
            | "hand crossbow"
            | "heavy crossbow"
            | "javelin"
            | "light crossbow"
            | "light hammer"
            | "longbow"
            | "longsword"
            | "mace"
            | "maul"
            | "morningstar"
            | "musket"
            | "pike"
            | "pistol"
            | "quarterstaff"
            | "scimitar"
            | "shortbow"
            | "shortsword"
            | "sickle"
            | "sling"
            | "spear"
            | "trident"
            | "warhammer"
            | "war pick"
            | "whip"
    )
}

pub fn get_mastery_property(weapon_name: &str) -> &'static str {
    match weapon_name.to_lowercase().as_str() {
        "battleaxe" => "Topple",
        "blowgun" => "Vex",
        "club" => "Slow",
        "dagger" => "Nick",
        "dart" => "Vex",
        "flail" => "Sap",
        "glaive" => "Graze",
        "greataxe" => "Cleave",
        "greatsword" => "Graze",
        "halberd" => "Cleave",
        "handaxe" => "Vex",
        "hand crossbow" => "Vex",
        "heavy crossbow" => "Push",
        "javelin" => "Slow",
        "light crossbow" => "Slow",
        "light hammer" => "Nick",
        "longbow" => "Slow",
        "longsword" => "Sap",
        "mace" => "Sap",
        "maul" => "Topple",
        "morningstar" => "Sap",
        "musket" => "Slow",
        "pike" => "Push",
        "pistol" => "Vex",
        "quarterstaff" => "Topple",
        "scimitar" => "Nick",
        "shortbow" => "Vex",
        "shortsword" => "Vex",
        "sickle" => "Nick",
        "sling" => "Slow",
        "spear" => "Sap",
        "trident" => "Topple",
        "warhammer" => "Topple",
        "war pick" => "Sap",
        "whip" => "Slow",
        _ => "—",
    }
}

pub fn get_mastery_description(mastery_name: &str) -> &'static str {
    match mastery_name.to_lowercase().as_str() {
        "cleave" => {
            "After a melee hit, attack a second creature within your reach and 5 ft. of the first target. It takes the weapon's damage without your ability modifier (a negative modifier still counts)."
        }
        "graze" => {
            "A miss still deals damage equal to the ability modifier used for the attack, of the weapon's damage type. Only a higher modifier increases it."
        }
        "nick" => {
            "The extra attack from the Light property is part of the Attack action and leaves your Bonus Action free. Still one extra attack per turn."
        }
        "push" => {
            "A hit moves a target up to one size larger than you as far as 10 ft. straight back."
        }
        "sap" => {
            "A hit gives the target Disadvantage on its next attack roll. Lasts until your next turn starts."
        }
        "slow" => {
            "A damaging hit lowers the target's Speed by 10 ft. until your next turn starts. More hits do not lower it further."
        }
        "topple" => {
            "A hit calls for a Constitution save against DC 8 + Proficiency Bonus + the ability modifier of the attack. Failure knocks the target Prone."
        }
        "vex" => {
            "A damaging hit gives you Advantage on your next attack roll against the same target. Lasts until your next turn ends."
        }
        _ => "No description available.",
    }
}
