# RinGoTo

Apple II / IIe emulator for Sharp X68000 (Human68k).

[English](#english) | [日本語](#日本語)

---

## English

### Download

Download `RINGOTO.X` (or `RinGoTo-<version>.zip`) from [GitHub Releases](https://github.com/toyoshim-i/RinGoTo/releases/latest) and copy it to your X68000 disk.
Requires Human68k (v3.02 recommended) and 2 MB+ RAM.

### Required ROMs

Place these ROM files (not included) in the same directory as `RINGOTO.X`:

| File | Size | Notes |
| --- | --- | --- |
| `APPLE2E.ROM` or `APPLE2.ROM` | 16 / 32 KB (IIe) or 12 KB (II+) | Required. Prefers `APPLE2E.ROM` (Enhanced IIe); falls back to `APPLE2.ROM` |
| `DISK2.ROM` | 256 B | Required for floppies (Slot 6 Disk II 16-sector boot ROM) |

### Usage

```text
RINGOTO [options] [image1 [image2 ...]]
```

Positional arguments auto-detect 140 KB floppies (`.dsk`/`.do`/`.po`, 35/36 tracks → Slot 6 Disk II) vs. larger HDD images (`.po`/`.hdv`/`.2mg` → Slot 7 ProDOS HDD). With no arguments, boots into ROM Applesoft BASIC.

- `-iiplus` — Force Apple II Plus mode (`APPLE2.ROM` / 6502)
- `-hd1 <file>`, `-hd2 <file>` — Mount Slot 7 HDD 1 / 2
- `-ro`, `-ro1`, `-ro2`, `-rohd1`, `-rohd2` — Write-protect all / Disk II 1–2 / HDD 1–2
- `-h`, `/?` — Show help

### Controls

- `OPT.1` — Open / close System Menu
- `OPT.2 + T/V/F/I/A/C/O` — Toggle `SPEED`, `VBL`, `FRAME`, `INPUT`, `AUDIO`, `CRT`, `OSD` live during emulation
- `XF1`/`XF3` → Button 0 (Open-Apple), `XF2`/`XF4` → Button 1 (Solid-Apple), `XF5` → Button 2 (always active)
- Joypad / Mouse / CyberStick — Selected via `INPUT` in the menu

### System Menu (`OPT.1`)

Press `OPT.1` to open (`ESC` or `OPT.1` to close).
Use `↑`/`↓` (`K`/`J`) to move, `CR`/`Space` to select (`<EJECT>` in the file browser unmounts), `←`/`→` to toggle `[RO]`/`[RW]` or cycle values, or press the bracketed key directly.

| Item | Description |
| --- | --- |
| `[1]`–`[2] DSK 1/2` | Mount/eject Slot 6 floppy (`.dsk`/`.do`/`.po`). `←`/`→` toggles `[RO]`/`[RW]`. |
| `[3]`–`[4] HDD 1/2` | Mount/eject Slot 7 HDD (`.po`/`.hdv`/`.2mg`). `←`/`→` toggles `[RO]`/`[RW]`. |
| `[T] SPEED` | `SYNC` (real ~1.02 MHz) / `TURBO` (uncapped). |
| `[V] VBL` | Vertical blank timing (`$C019`): `CYCLE` (~60 Hz), `HOST 1/1` (~55 Hz), `HOST 1/2` (~28 Hz). |
| `[F] FRAME` | Screen refresh rate: `1/1 (55Hz)`, `1/2 (28Hz)`, `1/3 (18Hz)`. |
| `[I] INPUT` | `JOYPAD (2P+XF)` (default), `MOUSE (1P+XF)`, `CYBERSTICK (+XF)` (auto-detected). |
| `[A] AUDIO` | `OPM (FM)` (FM speaker sound) / `OFF`. |
| `[C] CRT` | `COLOR` / `WHITE` / `GREEN` — `WHITE`/`GREEN` disable color artifacts for crisp 1-dot HIRES and 560×192 DHGR. |
| `[O] OSD` | `ON` / `OFF` — Bottom status bar (drive lamps, active setting icons, speed `%`). |
| `[R] RESET APPLE II` | Cold reset (keeps mounted disks). |
| `[Q] QUIT TO HUMAN68K` | Save pending disk writes and exit. |

### Development

- Build & contributing: [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md)
- Design doc: [docs/DESIGN.md](docs/DESIGN.md)

---

## 日本語

### ダウンロード

[GitHub Releases](https://github.com/toyoshim-i/RinGoTo/releases/latest) から `RINGOTO.X`（または `RinGoTo-<version>.zip`）をダウンロードし、X68000 のディスクへ配置してください。
Human68k（v3.02 推奨）・メモリ 2 MB 以上が必要です。

### 必要な ROM ファイル

以下の ROM ファイル（別用意）を `RINGOTO.X` を起動するディレクトリに配置してください。

| ファイル名 | サイズ | 備考 |
| --- | --- | --- |
| `APPLE2E.ROM` または `APPLE2.ROM` | 16 / 32 KB（IIe）または 12 KB（II+） | 必須。`APPLE2E.ROM`（Enhanced IIe）を優先読込、無ければ `APPLE2.ROM` |
| `DISK2.ROM` | 256 B | フロッピー使用時必須（Slot 6 Disk II 16 セクタ用ブート ROM） |

### 使い方

```text
RINGOTO [オプション] [イメージ1 [イメージ2 ...]]
```

イメージを引数に渡すとサイズから自動判別します（35/36 トラックの `.dsk`/`.do`/`.po` → Slot 6 Disk II、それ以上の `.po`/`.hdv`/`.2mg` → Slot 7 ProDOS HDD）。引数なしで ROM 版 Applesoft BASIC を起動します。

- `-iiplus` — Apple II Plus モード（`APPLE2.ROM` / 6502）を強制
- `-hd1 <file>`, `-hd2 <file>` — Slot 7 HDD 1 / 2 を明示マウント
- `-ro`, `-ro1`, `-ro2`, `-rohd1`, `-rohd2` — 全ドライブ / Disk II 1–2 / HDD 1–2 を書き込み禁止
- `-h`, `/?` — ヘルプ表示

### 操作

- `OPT.1` — 設定メニューを開く / 閉じる
- `OPT.2 + T/V/F/I/A/C/O` — 実行中に `SPEED` / `VBL` / `FRAME` / `INPUT` / `AUDIO` / `CRT` / `OSD` を直接切替
- `XF1`/`XF3` → ボタン 0（Open-Apple）、`XF2`/`XF4` → ボタン 1（Solid-Apple）、`XF5` → ボタン 2（全モード共通）
- ジョイパッド / マウス / サイバースティック — メニューの `INPUT` で切替

### 設定メニュー (`OPT.1`)

実行中に `OPT.1` で開きます（`ESC` または `OPT.1` で戻る）。
`↑`/`↓`（`K`/`J`）で移動、`CR`/`Space` で決定（ファイル選択先頭の `<EJECT>` で取り出し）、`←`/`→` で `[RO]`/`[RW]` や設定値を切替。項目先頭のキーでも直接操作できます。

| 項目 | 内容 |
| --- | --- |
| `[1]`–`[2] DSK 1/2` | Slot 6 フロッピー（`.dsk`/`.do`/`.po`）のマウント／取り出し。`←`/`→` で `[RO]`/`[RW]` 切替。 |
| `[3]`–`[4] HDD 1/2` | Slot 7 HDD（`.po`/`.hdv`/`.2mg`）のマウント／取り出し。`←`/`→` で `[RO]`/`[RW]` 切替。 |
| `[T] SPEED` | `SYNC`（実機相当 1.02 MHz）／ `TURBO`（上限なし）。 |
| `[V] VBL` | 垂直帰線タイミング（`$C019`）：`CYCLE`（約 60 Hz）、`HOST 1/1`（約 55 Hz）、`HOST 1/2`（約 28 Hz）。 |
| `[F] FRAME` | 画面の更新頻度：`1/1 (55Hz)`、`1/2 (28Hz)`、`1/3 (18Hz)`。 |
| `[I] INPUT` | `JOYPAD (2P+XF)`（既定）、`MOUSE (1P+XF)`、`CYBERSTICK (+XF)`（接続時は自動選択）。 |
| `[A] AUDIO` | `OPM (FM)`（FM 音源によるスピーカ音）／ `OFF`。 |
| `[C] CRT` | `COLOR` ／ `WHITE` ／ `GREEN` — `WHITE`/`GREEN` は色滲みなしの 1 ドットモノクロ表示（HIRES・560×192 DHGR 対応）。 |
| `[O] OSD` | `ON` / `OFF` — 画面下部の状態表示（ドライブランプ、各設定アイコン、実行速度 `%`）。 |
| `[R] RESET APPLE II` | コールドリセット（マウント中のディスクは維持）。 |
| `[Q] QUIT TO HUMAN68K` | 未保存の変更を書き戻して終了。 |

### 開発者向け

- ビルド・テスト手順: [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md)
- 設計ドキュメント: [docs/DESIGN.md](docs/DESIGN.md)
