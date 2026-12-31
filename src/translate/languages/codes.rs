// SPDX-License-Identifier: GPL-3.0-only
//! Google 翻译目标语言代码表：顺序为简体中文、英语、俄语、韩语、日语，其后为 Google 其余语言顺序。

pub const LANGUAGES: [&str; 249] = [
    "zh-CN", "en", "ru", "ko", "ja", "ab", "sq", "aa", "ar", "alz", "am", "ach", "as", "az", "awa", "av", "ee", "ay",
    "ga", "et", "or", "oc", "om", "os", "tpi", "bew", "ban", "ba", "eu", "btx", "bbc", "bts", "bci", "be", "bm", "pag",
    "pam", "bg", "nso", "bem", "bik", "bal", "is", "pl", "bs", "fa", "bho", "bua", "br", "bo", "chm", "ch", "ce",
    "chk", "cv", "tn", "ts", "fa-AF", "tt", "da", "shn", "tet", "de", "dv", "dyu", "tiv", "din", "doi", "ndc-ZW", "nr",
    "dov", "bm-Nkoo", "fo", "fr", "fr-CA", "sa", "tl", "fj", "fi", "fon", "fy", "fur", "ff", "kg", "km", "kl", "ka",
    "gom", "gu", "gn", "cnh", "kk", "ht", "ha", "nl", "hrx", "ky", "ktu", "gl", "ca", "gaa", "cs", "kac", "kn", "kr",
    "kha", "kek", "kv", "xh", "co", "crh-Latn", "crh", "hr", "qu", "ku", "ckb", "trp", "la", "ltg", "lv", "lo", "lt",
    "lij", "li", "ln", "rn", "luo", "lg", "lb", "rw", "lmo", "ro", "rom", "mad", "gv", "mg", "mwr", "mt", "mr", "ml",
    "ms", "ms-Arab", "mk", "mh", "mam", "mai", "mfe", "mi", "mni-Mtei", "mn", "bn", "min", "lus", "my", "hmn", "nhe",
    "af", "st", "new", "ne", "nus", "no", "pap", "pa", "pa-Arab", "pt", "pt-PT", "ps", "ny", "cgg", "lua", "ak", "sv",
    "zap", "se", "sm", "sr", "kri", "crs", "sg", "sat", "sat-Latn", "si", "eo", "sk", "sl", "ss", "sw", "gd", "sus",
    "ceb", "so", "tg", "ber-Latn", "ber", "ty", "te", "ta", "th", "to", "ti", "tcy", "tum", "tyv", "tr", "tk", "war",
    "mak", "cy", "vec", "ug", "ve", "wo", "udm", "ur", "uk", "uz", "es", "szl", "scn", "iw", "el", "hil", "haw", "sd",
    "hu", "sn", "su", "jam", "sah", "hy", "ace", "iba", "ig", "ilo", "it", "yi", "iu-Latn", "iu", "hi", "id", "yua",
    "yo", "yue", "vi", "jw", "zh-TW", "dz", "zu",
];
