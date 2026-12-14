#!/usr/bin/env python3
"""Print the pinned table of translation models for crates/engine/src/translate/catalog.rs.

Reads metadata from the Hugging Face API (revision, sizes, SHA-256, config
token ids) and hashes small tokenizer files kept in git; downloads no model. Run it again to move to newer revisions.
"""
import hashlib, json, urllib.request

# (code, English name, own name, repo, language tag the model needs, or "")
TARGETS = [
    ("es", "Spanish", "Español", "Xenova/opus-mt-en-es", ""),
    ("fr", "French", "Français", "Xenova/opus-mt-en-fr", ""),
    ("de", "German", "Deutsch", "Xenova/opus-mt-en-de", ""),
    ("it", "Italian", "Italiano", "Xenova/opus-mt-en-it", ""),
    ("pt", "Portuguese", "Português", "Xenova/opus-mt-en-ROMANCE", ">>pt_br<<"),
    ("tr", "Turkish", "Türkçe", "onnx-community/opus-mt-tc-big-en-tr", ""),
    ("nl", "Dutch", "Nederlands", "Xenova/opus-mt-en-nl", ""),
    ("ru", "Russian", "Русский", "Xenova/opus-mt-en-ru", ""),
    ("uk", "Ukrainian", "Українська", "Xenova/opus-mt-en-uk", ""),
    ("sv", "Swedish", "Svenska", "Xenova/opus-mt-en-sv", ""),
    ("da", "Danish", "Dansk", "Xenova/opus-mt-en-da", ""),
    ("fi", "Finnish", "Suomi", "Xenova/opus-mt-en-fi", ""),
    ("cs", "Czech", "Čeština", "Xenova/opus-mt-en-cs", ""),
    ("hu", "Hungarian", "Magyar", "Xenova/opus-mt-en-hu", ""),
    ("ro", "Romanian", "Română", "Xenova/opus-mt-en-ro", ""),
    ("id", "Indonesian", "Bahasa Indonesia", "Xenova/opus-mt-en-id", ""),
    ("vi", "Vietnamese", "Tiếng Việt", "Xenova/opus-mt-en-vi", ""),
    ("ar", "Arabic", "العربية", "Xenova/opus-mt-en-ar", ""),
    ("hi", "Hindi", "हिन्दी", "Xenova/opus-mt-en-hi", ""),
    ("zh", "Chinese", "中文", "Xenova/opus-mt-en-zh", ""),
    ("af", "Afrikaans", "Afrikaans", "Xenova/opus-mt-en-af", ""),
]
# Songs sung in these go to English with their own model (better than the
# general one). Portuguese and Romanian share the Romance one.
SOURCES = [
    ("tr", "Turkish", "Türkçe", "onnx-community/opus-mt-tc-big-tr-en", ""),
    ("es", "Spanish", "Español", "Xenova/opus-mt-es-en", ""),
    ("fr", "French", "Français", "Xenova/opus-mt-fr-en", ""),
    ("de", "German", "Deutsch", "Xenova/opus-mt-de-en", ""),
    ("it", "Italian", "Italiano", "Xenova/opus-mt-it-en", ""),
    ("pt", "Portuguese", "Português", "Xenova/opus-mt-ROMANCE-en", ""),
    ("ro", "Romanian", "Română", "Xenova/opus-mt-ROMANCE-en", ""),
    ("nl", "Dutch", "Nederlands", "Xenova/opus-mt-nl-en", ""),
    ("ru", "Russian", "Русский", "Xenova/opus-mt-ru-en", ""),
    ("uk", "Ukrainian", "Українська", "Xenova/opus-mt-uk-en", ""),
    ("pl", "Polish", "Polski", "Xenova/opus-mt-pl-en", ""),
    ("sv", "Swedish", "Svenska", "Xenova/opus-mt-sv-en", ""),
    ("da", "Danish", "Dansk", "Xenova/opus-mt-da-en", ""),
    ("fi", "Finnish", "Suomi", "Xenova/opus-mt-fi-en", ""),
    ("et", "Estonian", "Eesti", "Xenova/opus-mt-et-en", ""),
    ("cs", "Czech", "Čeština", "Xenova/opus-mt-cs-en", ""),
    ("hu", "Hungarian", "Magyar", "Xenova/opus-mt-hu-en", ""),
    ("ar", "Arabic", "العربية", "Xenova/opus-mt-ar-en", ""),
    ("hi", "Hindi", "हिन्दी", "Xenova/opus-mt-hi-en", ""),
    ("id", "Indonesian", "Bahasa Indonesia", "Xenova/opus-mt-id-en", ""),
    ("vi", "Vietnamese", "Tiếng Việt", "Xenova/opus-mt-vi-en", ""),
    ("th", "Thai", "ไทย", "Xenova/opus-mt-th-en", ""),
    ("zh", "Chinese", "中文", "Xenova/opus-mt-zh-en", ""),
    ("ja", "Japanese", "日本語", "Xenova/opus-mt-ja-en", ""),
    ("ko", "Korean", "한국어", "Xenova/opus-mt-ko-en", ""),
]
# Songs in other languages go to English first with this one.
TO_ENGLISH = ("mul", "Any language", "", "Xenova/opus-mt-mul-en", "")

FILES = ["onnx/encoder_model_quantized.onnx", "onnx/decoder_model_quantized.onnx", "tokenizer.json", "vocab.json"]


def get(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return json.load(r)


def pin(entry):
    code, name, own, repo, tag = entry
    info = get(f"https://huggingface.co/api/models/{repo}")
    rev = info["sha"]
    tree = {f["path"]: f for f in get(f"https://huggingface.co/api/models/{repo}/tree/{rev}?recursive=1")}
    cfg = get(f"https://huggingface.co/{repo}/raw/{rev}/config.json")
    files = []
    for path in FILES:
        f = tree[path]
        lfs = f.get("lfs")
        if lfs:
            sha = lfs["oid"]
        else:
            # Small files kept in git itself: hash them here (read into memory only).
            with urllib.request.urlopen(f"https://huggingface.co/{repo}/resolve/{rev}/{path}", timeout=120) as r:
                b = r.read()
            assert len(b) == f["size"]
            sha = hashlib.sha256(b).hexdigest()
        files.append((path, f["size"], sha))
    return code, name, own, repo, tag, rev, cfg["decoder_start_token_id"], cfg["eos_token_id"], cfg["pad_token_id"], files


def rust(p):
    code, name, own, repo, tag, rev, start, eos, pad, files = p
    slug = repo.split("/")[1]
    fs = ",\n".join(
        f'            f("{slug}-{path.split("/")[-1]}", "https://huggingface.co/{repo}/resolve/{rev}/{path}", {size}, "{sha}")'
        for path, size, sha in files
    )
    return f'''    Pair {{
        code: "{code}",
        name: "{name}",
        own_name: "{own}",
        tag: "{tag}",
        start_token: {start},
        eos_token: {eos},
        pad_token: {pad},
        files: [
{fs},
        ],
    }}'''


print("// Generated by tools/pin_translation_models.py: don't edit by hand.")
print("pub const TO_ENGLISH: Pair = " + rust(pin(TO_ENGLISH)).lstrip() + ";\n")
print("pub const TARGETS: [Pair; %d] = [" % len(TARGETS))
print(",\n".join(rust(pin(t)) for t in TARGETS) + ",")
print("];")
print()
print("pub const SOURCES: [Pair; %d] = [" % len(SOURCES))
print(",\n".join(rust(pin(t)) for t in SOURCES) + ",")
print("];")
