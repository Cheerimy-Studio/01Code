#!/usr/bin/env python3
"""把社区投稿 Issue 落成官方清单文件。

流程：社区按 `.github/ISSUE_TEMPLATE/plugin-submission.yml` 提交 Issue →
管理员打 `approved` 标签 → `community-submission` 工作流调用本脚本 →
校验通过后写入 `plugins/<id>.json` 或 `skills/<id>/`，由工作流提交并回复。

设计要点：
- **保留原作者**：清单里的 `author` 用投稿人声明的原作者，另加 `submitted_by`
  记录提交 Issue 的账号，两者都不被覆盖。
- **不静默覆盖**：目标已存在时要求版本号更高，否则拒绝并说明。
- **永远退出 0**：结果通过 `$GITHUB_OUTPUT` 的 `result` / `message` 传回，
  工作流据此决定提交还是回复失败原因——失败也要能在 Issue 里说清楚。
"""

import json
import os
import re
import sys

ID_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{0,47}$")
PLUGIN_KINDS = {"provider", "fai", "clash", "other"}

SECTION_RE = re.compile(r"^###\s+(.+?)\s*$", re.MULTILINE)
FENCE_RE = re.compile(r"```[a-zA-Z0-9_-]*\s*\n(.*?)```", re.DOTALL)


def sections(body: str) -> dict:
    """把 Issue 表单渲染出的 `### 标题` 段落拆成 {标题: 内容}。"""
    out = {}
    matches = list(SECTION_RE.finditer(body))
    for i, m in enumerate(matches):
        start = m.end()
        end = matches[i + 1].start() if i + 1 < len(matches) else len(body)
        out[m.group(1).strip()] = body[start:end].strip()
    return out


def pick(sec: dict, *names: str) -> str:
    for n in names:
        for key, value in sec.items():
            if key.startswith(n):
                return value
    return ""


def unfence(text: str) -> str:
    """取第一个代码块的内容；没有代码块就原样返回。"""
    m = FENCE_RE.search(text)
    return m.group(1).strip() if m else text.strip()


def version_tuple(v: str) -> tuple:
    nums = re.findall(r"\d+", v.split("-")[0])
    return tuple(int(n) for n in nums) if nums else (0,)


def fail(msg: str) -> int:
    emit("error", msg)
    return 0


def emit(result: str, message: str, **extra) -> None:
    print(f"[{result}] {message}")
    path = os.environ.get("GITHUB_OUTPUT")
    if not path:
        return
    with open(path, "a", encoding="utf-8") as fh:
        fh.write(f"result={result}\n")
        # 多行输出走分隔符语法
        fh.write("message<<__EOF__\n" + message + "\n__EOF__\n")
        for key, value in extra.items():
            fh.write(f"{key}<<__EOF__\n{value}\n__EOF__\n")


def main() -> int:
    if len(sys.argv) < 2:
        return fail("用法：community_submission.py <issue-body.md> [--author LOGIN]")
    body_path = sys.argv[1]
    submitter = ""
    if "--author" in sys.argv:
        submitter = sys.argv[sys.argv.index("--author") + 1]

    with open(body_path, encoding="utf-8") as fh:
        body = fh.read()

    sec = sections(body)
    if not sec:
        return fail("没有识别到表单字段。请用「插件 / 技能投稿」模板重新提交。")

    kind_raw = pick(sec, "类型").lower()
    is_skill = "技能" in kind_raw or "skill" in kind_raw
    is_plugin = "插件" in kind_raw or "plugin" in kind_raw
    if not (is_skill or is_plugin):
        return fail(f"类型无法识别：{kind_raw or '（空）'}。请选择「插件」或「技能」。")

    item_id = pick(sec, "ID").strip().lower()
    if not ID_RE.match(item_id):
        return fail(
            f"ID 不合法：`{item_id or '（空）'}`。"
            "只允许小写字母、数字、短横线和下划线，且以字母或数字开头，最长 48 字符。"
        )

    author = pick(sec, "原作者").strip() or submitter or "community"
    manifest_raw = unfence(pick(sec, "清单 JSON", "清单"))
    if not manifest_raw:
        return fail("清单 JSON 为空。")

    try:
        manifest = json.loads(manifest_raw)
    except json.JSONDecodeError as e:
        return fail(f"清单 JSON 解析失败：第 {e.lineno} 行第 {e.colno} 列，{e.msg}")
    if not isinstance(manifest, dict):
        return fail("清单 JSON 必须是一个对象。")

    for field in ("name", "description", "version"):
        if not str(manifest.get(field, "")).strip():
            return fail(f"清单缺少必填字段 `{field}`。")

    # 表单里的 ID / 原作者是权威值，清单里写错也以表单为准。
    manifest["id"] = item_id
    manifest["author"] = author
    if submitter:
        manifest["submitted_by"] = submitter
    if is_plugin:
        kind = str(manifest.get("kind", "provider")).lower()
        if kind not in PLUGIN_KINDS:
            return fail(f"插件 `kind` 不支持：{kind}。可选 {', '.join(sorted(PLUGIN_KINDS))}。")
        manifest["kind"] = kind
        target = os.path.join("plugins", f"{item_id}.json")
        if os.path.exists(target):
            try:
                with open(target, encoding="utf-8") as fh:
                    old = json.load(fh)
            except (OSError, json.JSONDecodeError):
                old = {}
            if version_tuple(str(manifest["version"])) <= version_tuple(
                str(old.get("version", "0"))
            ):
                return fail(
                    f"`{item_id}` 已存在且版本为 {old.get('version', '?')}，"
                    f"投稿版本 {manifest['version']} 不更高，拒绝覆盖。"
                )
        os.makedirs("plugins", exist_ok=True)
        with open(target, "w", encoding="utf-8") as fh:
            json.dump(manifest, fh, ensure_ascii=False, indent=2, sort_keys=True)
            fh.write("\n")
        files = [target]
    else:
        skill_md = unfence(pick(sec, "SKILL.md", "SKILL"))
        if not skill_md:
            return fail("技能投稿必须提供 SKILL.md 内容。")
        target_dir = os.path.join("skills", item_id)
        target = os.path.join(target_dir, "SKILL.md")
        if os.path.exists(target):
            try:
                with open(os.path.join(target_dir, "skill.json"), encoding="utf-8") as fh:
                    old = json.load(fh)
            except (OSError, json.JSONDecodeError):
                old = {}
            if version_tuple(str(manifest["version"])) <= version_tuple(
                str(old.get("version", "0"))
            ):
                return fail(
                    f"技能 `{item_id}` 已存在且版本为 {old.get('version', '?')}，"
                    f"投稿版本 {manifest['version']} 不更高，拒绝覆盖。"
                )
        os.makedirs(target_dir, exist_ok=True)
        with open(target, "w", encoding="utf-8") as fh:
            fh.write(skill_md.rstrip() + "\n")
        with open(os.path.join(target_dir, "skill.json"), "w", encoding="utf-8") as fh:
            json.dump(manifest, fh, ensure_ascii=False, indent=2, sort_keys=True)
            fh.write("\n")
        files = [os.path.join(target_dir, "SKILL.md"), os.path.join(target_dir, "skill.json")]

    noun = "技能" if is_skill else "插件"
    commit = f"feat(community): add {noun} {item_id} by {author}"
    summary = (
        f"已合并{noun} **{manifest['name']}**（`{item_id}` v{manifest['version']}）。\n\n"
        f"- 原作者：{author}\n"
        f"- 提交者：{submitter or '（未知）'}\n"
        f"- 文件：{', '.join(f'`{f}`' for f in files)}\n\n"
        "客户端「插件中心 → 官方市场」刷新后即可看到。"
    )
    emit("ok", summary, commit_message=commit)
    return 0


if __name__ == "__main__":
    sys.exit(main())
