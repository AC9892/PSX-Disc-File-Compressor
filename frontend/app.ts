import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { ask, open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir, openUrl } from '@tauri-apps/plugin-opener';
import './styles.css';

type Disc = { platform?: string; media?: string; serial?: string; region?: string; volume_id?: string; boot_executable?: string; title?: string; disc_number?: number };
type Source = { cue_path: string; bin_path: string; referenced_bin_name: string; bin_file_count: number; bin_size: number; cue_size: number; track_count: number; data_track_count: number; disc: Disc };
type Manifest = { format_version: number; format_minor?: number; created_utc: string; bin: { name: string; source_name?: string; size: number; sha256: string }; cue: { name: string; size: number; sha256: string }; disc: Disc; compression: string; zstd_level: number; chunk_size: number; chunk_count: number };
type PxInfo = { manifest: Manifest; px1_size: number; container_sha256: string };
type Report = PxInfo & { chunks_verified: number; container_verified: boolean; bin_verified: boolean; cue_verified: boolean };
type Progress = { stage: string; done: number; total: number; bytes_written: number; elapsed_seconds: number };
type Mode = 'compress' | 'collection' | 'extract' | 'verify' | 'settings';
type Ps2Source = { path: string; platform: string; media: string; format: string; serial?: string; volume_id?: string; title?: string; files: string[]; original_size: number; compressed_size?: number; confidence: string };
type ChdReport = { manifest: { disc: Ps2Source; files: { name: string; size: number; sha256: string }[]; chd_size: number; exact_restoration_verified: boolean }; verified: boolean; warning?: string };
type Ps3Info = { path: string; platform: string; media: string; format: string; original_name: string; original_size: number; archive_size?: number; sha256?: string; title_id?: string; title?: string; confidence: string };
type Ps3Report = { info: Ps3Info; verified: boolean };

document.querySelector<HTMLDivElement>('#app')!.innerHTML = `
  <nav class="modebar" aria-label="Mode">
    <button data-mode="compress" class="selected">Compress</button>
    <button data-mode="collection">Collection</button>
    <button data-mode="extract">Extract</button>
    <button data-mode="verify">Verify</button>
    <button data-mode="settings" class="settingsButton">Settings</button>
  </nav>
  <dialog id="pclzCertificateDialog">
    <div class="pageActions"><strong>Collection certificate</strong><button id="certClose">Close</button></div>
    <div class="field"><label for="certPassword">Password</label><input id="certPassword" type="password" autocomplete="off"></div>
    <button id="certRead">Read certificate</button>
    <button id="certCompare">Compare with selected archive</button>
    <button id="certPlain">Save plain copy</button><button id="certBinary">Save encoded copy</button>
    <pre id="certText" class="certificateSource"></pre>
  </dialog>
  <main>
  <section id="collectionPane" class="collectionPane" aria-label="Universal collection" hidden>
    <div class="collectionViewActions">
      <button id="collectionOpen">Open collection archive</button>
      <button id="collectionShowDraft" hidden>Back to draft</button>
      <button id="collectionExtractAll" hidden>Open in Extract</button>
      <button id="collectionVerifyAll" hidden>Open in Verify</button>
    </div>
    <div id="collectionArchiveHeader" class="collectionArchiveHeader" hidden></div>
    <div id="collectionDraftToolbar" class="collectionToolbar">
      <label for="collectionName">Collection name</label>
      <input id="collectionName" maxlength="120">
      <button id="collectionAdd">Add game or disc set</button>
    </div>
    <div id="collectionTotals" class="collectionStats" aria-live="polite"></div>
    <div id="collectionGames" class="collectionList" aria-label="Games in this collection">
      <p class="muted">Add a game or disc set to start a collection.</p>
    </div>
    <fieldset id="collectionOutput" class="collectionOutput"><legend>Collection output</legend>
      <div class="field pathfield"><label for="collectionPath">Archive</label><input id="collectionPath" placeholder="Choose a .pclz destination"><button id="collectionBrowse" aria-label="Browse for collection output">Browse</button></div>
      <div class="collectionOptions"><span>Compression: Automatic (native, zstd, or raw)</span>
        <label><input id="collectionCert" type="checkbox"> Export verification certificate</label>
        <select id="collectionCertMode" aria-label="Collection certificate storage mode" disabled><option value="1">Encoded</option><option value="0">Plain</option><option value="2">Encrypted</option></select>
        <input id="collectionCertPassword" type="password" autocomplete="new-password" aria-label="Collection certificate password" placeholder="Certificate password" hidden>
      </div>
      <div class="pageActions">
        <button id="collectionViewOutput" hidden>View archive</button>
        <button id="collectionPreview" hidden>Preview certificate</button>
        <button id="collectionCompress" class="defaultAction" disabled>Compress collection</button>
      </div>
    </fieldset>
    <div id="collectionResults" class="collectionStats" aria-live="polite" hidden></div>
  </section>
  <section id="settingsPane" class="settingsDialog page" aria-label="Game Information and Artwork settings" hidden><h2>Game Information &amp; Artwork</h2>
    <fieldset><legend>Game detection</legend>
      <label><input type="checkbox" id="settingDetect"> Enable automatic game detection</label>
      <label><input type="checkbox" id="settingPanel"> Show game information panel</label>
      <label><input type="checkbox" id="settingRegion"> Identify region and disc number</label>
    </fieldset>
    <fieldset><legend>Artwork</legend>
      <label><input type="checkbox" id="settingArtwork"> Enable game cover artwork</label>
      <label><input type="checkbox" id="settingCover3d"> Prefer angled 3D PS1 and PS2 covers</label>
      <label for="collectionArtMode">Collection banner artwork</label>
      <select id="collectionArtMode"><option value="automatic">Automatic</option><option value="artwork">Artwork</option><option value="accent">Accent</option></select>
      <label><input type="checkbox" id="settingDownload"> Automatically download missing covers</label>
      <label><input type="checkbox" id="settingPreferLocal"> Prefer locally stored artwork</label>
      <label><input type="checkbox" id="settingCache"> Enable artwork caching</label>
      <label>Preferred style <select id="settingStyle"><option value="default">Flat front cover</option></select></label>
      <div class="field pathfield"><label for="settingsArtDir">Folder:</label><input id="settingsArtDir" readonly><button id="settingsBrowseArt">…</button></div>
      <p id="settingsArtSize" class="muted"></p>
      <div class="settingsActions"><button id="downloadArt">Download missing artwork</button><button id="clearArt">Clear artwork cache</button></div>
    </fieldset>
  </section>
    <div id="workspace" class="workspace"><div class="workLeft">
    <div class="supportedFormats" aria-label="Supported PlayStation disc formats">
      <div><strong>PS1</strong><span>BIN/CUE → PX1 or multi-disc PS1Z</span></div>
      <div><strong>PS2</strong><span>DVD ISO → PS2Z or CHD · CD BIN/CUE → CHD</span></div>
      <div><strong>PS3</strong><span>Blu-ray ISO → PS3Z</span></div>
      <small>One BIN per CUE</small>
    </div>
    <details class="artworkSettings"><summary>Artwork <span id="artworkSize">(separate local collection)</span></summary>
      <div class="field pathfield"><label for="artworkDir">Folder:</label><input id="artworkDir" readonly><button id="browseArtworkDir" title="Choose artwork folder">…</button></div>
      <small>PS1/PS2 covers stay local. PS3 covers come from <button id="artworkProvider" class="textButton">GameTDB</button> and are cached for offline use.</small>
    </details>
    <section id="compressPane" class="page">
      <fieldset><legend>Source disc</legend>
        <details>
          <summary>Multi-disc PS1 archive (.ps1z)</summary>
          <div class="actions"><button id="choosePs1z">Choose disc CUEs</button><button id="identifyPs1z" disabled>Match disc hashes</button><button id="signPs1z">Choose signing key</button><button id="clearPs1zKey" hidden>Clear key</button></div>
          <fieldset id="ps1zOrder"><legend>Disc order</legend><ol id="ps1zDiscs"></ol></fieldset>
          <label for="ps1zTitle">Collection title</label><input id="ps1zTitle" maxlength="200">
          <button id="makePs1z" disabled>Compress collection</button><button id="exportPs1Manifest" disabled>Export .2rt</button>
        </details>
        <div class="field pathfield"><label for="cuePath">Disc:</label><input id="cuePath" readonly placeholder="Select a CUE or ISO"><button id="browseCue" title="Browse for disc" aria-label="Browse for disc">…</button></div>
        <div class="field pathfield"><label for="binPath">BIN:</label><input id="binPath" readonly placeholder="Located from CUE"><button id="browseBin" title="Select BIN manually" aria-label="Select BIN manually">…</button></div>
        <div id="sourceSummary" class="properties muted">Select or drop a CUE or ISO file.</div>
        <div id="ps1Artwork" class="artworkBox" hidden></div>
      </fieldset>
      <fieldset><legend>Output</legend>
        <div class="field pathfield"><label for="pxOutput">File:</label><input id="pxOutput" placeholder="Output .px1 path"><button id="browseOutput" title="Choose output PX1" aria-label="Choose output PX1">…</button></div>
        <div class="field shortfield"><label for="level">Compression:</label><select id="level"><option value="1">Fast</option><option value="6" selected>Balanced</option><option value="19">Maximum</option><option value="best">Best Size (slower)</option><option value="combined">Combine Best Two (Brotli + XZ)</option></select></div>
        <details id="advanced"><summary>Options…</summary>
          <div class="field shortfield"><label for="title">Title:</label><input id="title" placeholder="Optional description"></div>
          <div class="field numberfield"><label for="discNumber">Disc:</label><input id="discNumber" type="number" min="1" step="1" placeholder="Unknown"></div>
          <p class="note">Descriptions do not affect the preserved BIN/CUE bytes or hashes.</p>
        </details>
      </fieldset>
      <div class="pageActions"><button id="doCompress" class="defaultAction" disabled>Compress</button></div>
    </section>
    <section id="extractPane" class="page" hidden>
      <fieldset><legend>Source archive</legend>
        <div class="field pathfield"><label for="extractPath">File:</label><input id="extractPath" readonly placeholder="Select a disc archive"><button id="browseExtract" title="Browse for archive" aria-label="Browse for archive">…</button></div>
      </fieldset>
      <fieldset><legend>Disc information</legend><div id="extractSummary" class="properties muted">Select or drop a disc archive.</div><div id="extractArtwork" class="artworkBox" hidden></div></fieldset>
      <fieldset><legend>Output</legend>
        <div class="field pathfield"><label for="extractDir">Folder:</label><input id="extractDir" readonly placeholder="Select output folder"><button id="browseDir" title="Choose output folder" aria-label="Choose output folder">…</button></div>
      </fieldset>
      <div class="pageActions"><button id="doExtract" class="defaultAction" disabled>Extract</button></div>
    </section>
    <section id="verifyPane" class="page" hidden>
      <fieldset><legend>Source archive</legend>
        <div class="field pathfield"><label for="verifyPath">File:</label><input id="verifyPath" readonly placeholder="Select a disc archive"><button id="browseVerify" title="Browse for archive" aria-label="Browse for archive">…</button></div>
      </fieldset>
      <fieldset><legend>Disc information</legend><div id="verifySummary" class="properties muted">Verification checks the archive without extracting it.</div><div id="verifyArtwork" class="artworkBox" hidden></div></fieldset>
      <div class="pageActions"><button id="browseCert">Open .2rt.pclz certificate</button><button id="saveCert" hidden>Export certificate</button><select id="certStorage" aria-label="Certificate storage mode" hidden><option value="1">Encoded</option><option value="0">Plain</option><option value="2">Encrypted</option></select><input id="exportCertPassword" type="password" autocomplete="new-password" aria-label="Certificate password" placeholder="Certificate password" hidden><button id="doVerify" class="defaultAction" disabled>Verify</button></div>
    </section>
    <section id="ps2Pane" class="page" hidden>
      <fieldset><legend>Source disc</legend>
        <div class="field pathfield"><label for="ps2Path">Disc:</label><input id="ps2Path" readonly placeholder="Select ISO, CUE, or CHD"><button id="browsePs2">…</button></div>
        <div class="field pathfield"><label for="ps2Bin">BIN:</label><input id="ps2Bin" readonly placeholder="Located from CUE"><button id="browsePs2Bin">…</button></div>
        <div id="ps2Summary" class="properties muted">Select a PS2 disc image. Place chdman.exe beside the app or on PATH.</div>
        <div id="ps2Artwork" class="artworkBox" hidden></div>
        <div class="field shortfield"><label for="ps2Platform">Platform:</label><select id="ps2Platform"><option value="auto">Auto detect</option><option value="PlayStation">PlayStation (manual)</option><option value="PlayStation 2">PlayStation 2 (manual)</option><option value="PlayStation 3">PlayStation 3 (validate ISO)</option></select></div>
      </fieldset>
      <fieldset><legend>Output</legend>
        <div class="field"><label for="ps2Format">Format:</label><select id="ps2Format"><option value="ps2z">PS2Z (.ps2z)</option><option value="chd">CHD (.chd)</option></select></div>
        <div class="field pathfield"><label for="ps2Output">File:</label><input id="ps2Output" placeholder="Output archive path"><button id="browsePs2Output">…</button></div>
      </fieldset>
      <div class="pageActions"><button id="doPs2Batch">Batch ISO/CUE</button><button id="doPs2Compress" class="defaultAction">Compress</button></div>
    </section>
    <section id="ps3Pane" class="page" hidden>
      <fieldset><legend>Source disc</legend>
        <div class="field pathfield"><label for="ps3Path">ISO:</label><input id="ps3Path" readonly placeholder="Select a PS3 disc ISO"><button id="browsePs3">…</button></div>
        <div id="ps3Summary" class="properties muted">Select a PS3 ISO.</div>
        <div class="field shortfield"><label for="ps3ArtId">Art ID:</label><input id="ps3ArtId" placeholder="Detected title ID or optional manual ID" maxlength="9"></div>
        <div id="ps3Artwork" class="artworkBox" hidden></div>
      </fieldset>
      <fieldset><legend>Output</legend>
        <div class="field pathfield"><label for="ps3Output">File:</label><input id="ps3Output" placeholder="Output .ps3z path"><button id="browsePs3Output">…</button></div>
      </fieldset>
      <div class="pageActions"><button id="doPs3Compress" class="defaultAction" disabled>Compress</button></div>
    </section>
    </div><aside id="gamePanel" class="gamePanel" aria-label="Game information">
      <div id="coverPlaceholder" class="coverPlaceholder" aria-hidden="true">PS</div>
      <div id="gameArtwork" class="artworkBox"></div>
      <h2 id="gameTitle">PlayStation disc</h2>
      <p id="gameHint" class="muted">Select a disc to view game information.</p>
      <div id="gameDetails" class="gameDetails"></div>
      <details id="manualGame" hidden><summary>Identify manually</summary>
        <label>Title <input id="manualTitle" placeholder="Game title"></label>
        <label>Console <select id="manualPlatform"><option value="">Unknown</option><option value="PlayStation">PlayStation</option><option value="PlayStation 2">PlayStation 2</option><option value="PlayStation 3">PlayStation 3</option></select></label>
        <button id="saveManualGame">Apply</button>
      </details>
    </aside></div>
    <section id="activity" class="activity" hidden aria-live="polite">
      <strong id="activityTitle">Working…</strong><progress id="progress" max="100" value="0"></progress>
      <div id="jobNumbers" class="activityDetails"></div>
      <div class="pageActions"><button id="cancel">Cancel</button></div>
    </section>
    <section id="result" class="result" hidden aria-live="polite"></section>
    <div id="resultActions" class="pageActions" hidden><button id="openFolder">Show in folder</button><button id="verifyResult">Verify PX1</button></div>
  </main>
  <footer>
    <section id="logPane" class="logPane" hidden>
      <div class="logHeader"><strong>Log</strong><div><button id="copyLog">Copy</button><button id="saveLog">Save</button><button id="clearLog">Clear</button></div></div>
      <pre id="log" aria-live="polite"></pre>
    </section>
    <div class="statusbar"><span id="status">Ready</span><button id="toggleLog" aria-expanded="false">Show Log</button></div>
  </footer>
  <dialog id="coverDetail"><button id="closeCoverDetail">Close</button><img id="fullCover" alt="Full cover artwork"></dialog>`;

const el = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const input = (id: string) => el<HTMLInputElement>(id);
const text = (id: string, value: string) => { el<HTMLElement>(id).textContent = value; };
const size = (n: number) => n >= 1024 ** 3 ? `${(n / 1024 ** 3).toFixed(2)} GiB` : n >= 1024 ** 2 ? `${(n / 1024 ** 2).toFixed(1)} MiB` : n >= 1024 ? `${(n / 1024).toFixed(1)} KiB` : `${n} B`;
const known = (v?: string | number) => v == null || v === '' ? 'Unknown' : String(v);
const compressionName = (manifest: Manifest) => manifest.compression === 'stacked' ? 'Brotli + XZ (both layers)' : manifest.compression === 'mixed' ? 'Best Size (zstd/XZ, optional delta)' : `Zstandard (level ${manifest.zstd_level})`;
const escapeHtml = (s: string) => s.replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]!));
const base = (p: string) => p.split(/[\\/]/).pop() || p;
const parent = (p: string) => p.slice(0, Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/')));
const properties = (rows: [string, string][]) => `<dl>${rows.map(([key, value]) => `<dt>${escapeHtml(key)}</dt><dd>${escapeHtml(value)}</dd>`).join('')}</dl>`;

let mode: Mode = 'compress';
let source: Source | null = null;
let manualBinPath: string | null = null;
type Ps1zManifest = {
  metadata: { title: string };
  discs: { number: number; serial: string; files: { path: string; bytes: number }[] }[];
  signature: 'unsigned' | 'untrusted';
  public_key: string | null;
};
let extractPs1z: Ps1zManifest | null = null;
let verifyPs1z: Ps1zManifest | null = null;
let ps1zPaths: string[] = [];
const ps1zMatches = new Map<string, string>();
let ps1zKey: string | null = null;
let extractInfo: PxInfo | null = null;
let verifyInfo: PxInfo | null = null;
let extractChd: Ps2Source | null = null;
let verifyChd: Ps2Source | null = null;
let extractPs3: Ps3Info | null = null;
let verifyPs3: Ps3Info | null = null;
let ps3Source: Ps3Info | null = null;
let activeSource: 'ps1' | 'ps2' | 'ps3' = 'ps1';
let busy = false;
let lastOutput = '';
let cueLoadId = 0;
let extractLoadId = 0;
let verifyLoadId = 0;
let ps2LoadId = 0;
let ps3LoadId = 0;
let discSelectionId = 0;
let ps2Source: Ps2Source | null = null;
let ps2BinPath: string | null = null;
let artworkRoot = localStorage.getItem('artworkRoot') || '';
type Settings = { detect: boolean; panel: boolean; region: boolean; artwork: boolean; cover3d: boolean; download: boolean; preferLocal: boolean; cache: boolean };
const defaults: Settings = { detect: true, panel: true, region: true, artwork: true, cover3d: false, download: false, preferLocal: true, cache: true };
let settings: Settings = { ...defaults };
try { settings = { ...defaults, ...JSON.parse(localStorage.getItem('gameSettings') || '{}') }; } catch { /* Ignore invalid older settings. */ }
type GameInfo = { title?: string; platform?: string; serial?: string; region?: string; disc?: string; format?: string; bytes?: number; artworkId?: string };
const gameStates: Record<Mode, GameInfo | null> = { compress: null, collection: null, extract: null, verify: null, settings: null };
let lastWorkMode: Exclude<Mode, 'settings'> = 'compress';
let gameRenderId = 0;
function regionFor(id?: string, explicit?: string): string | undefined {
  if (!settings.region) return undefined;
  if (explicit) return explicit === 'USA' ? 'North America' : explicit;
  if (!id) return undefined;
  if (/^(SLUS|SCUS|BLUS|BCUS)/.test(id)) return 'North America';
  if (/^(SLES|SCES|BLES|BCES)/.test(id)) return 'Europe';
  if (/^(SLPS|SLPM|SCPS|BLJM|BLJS|BCJS)/.test(id)) return 'Japan';
  return undefined;
}
function titleFor(id?: string): string | undefined {
  if (['SLUS-00892', 'SLUS-00908', 'SLUS-00909', 'SLUS-00910'].includes(id ?? '')) return 'Final Fantasy VIII';
  if (id === 'BLJM85001') return 'Monster Hunter Portable 3rd HD';
  return undefined;
}
function discFor(id?: string, explicit?: number): string | undefined {
  if (!settings.region) return undefined;
  if (explicit) return String(explicit);
  const index = ['SLUS-00892', 'SLUS-00908', 'SLUS-00909', 'SLUS-00910'].indexOf(id ?? '');
  if (index >= 0) return String(index + 1);
  return undefined;
}
function renderGame() {
  const token = ++gameRenderId;
  el<HTMLElement>('gamePanel').hidden = !settings.panel;
  el<HTMLElement>('workspace').classList.toggle('withoutPanel', !settings.panel);
  if (!settings.panel) return;
  const game = gameStates[mode];
  const title = game?.title || (game ? 'Unknown PlayStation Disc' : 'PlayStation disc');
  text('gameTitle', title);
  text('gameHint', game ? (!game.title ? 'Title unavailable from disc metadata.' : '') : 'Select a disc to view game information.');
  el<HTMLElement>('gameDetails').innerHTML = game ? properties([
    ['Console:', known(game.platform)], ['Serial:', known(game.serial)],
    ['Region:', known(game.region)], ['Disc:', known(game.disc)],
    ['Format:', known(game.format)], ['Disc size:', game.bytes == null ? 'Unknown' : size(game.bytes)]
  ]) : '';
  el<HTMLElement>('manualGame').hidden = !game;
  el<HTMLElement>('coverPlaceholder').hidden = false;
  if (!settings.artwork || !game?.artworkId) { void showArtwork('gameArtwork', null); return; }
  const platform = game.platform === 'PlayStation' ? 'ps1' : game.platform === 'PlayStation 2' ? 'ps2' : game.platform === 'PlayStation 3' ? 'ps3' : null;
  if (!platform) { void showArtwork('gameArtwork', null); return; }
  void showArtwork('gameArtwork', { platform, serial: game.artworkId }, settings.download && settings.cache && platform === 'ps3').then(() => { if (token !== gameRenderId) return; });
}
function setGame(target: Mode, game: GameInfo | null) { gameStates[target] = game; if (mode === target) renderGame(); }
type ArtContext = { platform: 'ps1' | 'ps2' | 'ps3'; serial: string };
const artContexts: Record<string, ArtContext | null> = { ps1Artwork: null, ps2Artwork: null, ps3Artwork: null, extractArtwork: null, verifyArtwork: null, gameArtwork: null };

async function artworkStats() {
  if (!artworkRoot) return;
  try { const s = await invoke<{ files: number; bytes: number }>('artwork_stats', { root: artworkRoot });
    text('artworkSize', `(${s.files} images, ${size(s.bytes)})`);
    text('settingsArtSize', `${s.files} images · ${size(s.bytes)}`);
  } catch { text('artworkSize', '(folder unavailable)'); }
}
async function showArtwork(hostId: string, context: ArtContext | null, fetchPs3 = false) {
  if (!settings.artwork) context = null;
  artContexts[hostId] = context;
  const host = el<HTMLElement>(hostId); host.replaceChildren(); delete host.dataset.key; host.hidden = !context || (hostId !== 'gameArtwork' && settings.panel);
  if (hostId !== 'gameArtwork' && settings.panel) return;
  if (!context || !artworkRoot) return;
  const key = `${context.platform}:${context.serial}`; host.dataset.key = key;
  const picture = document.createElement('img'); picture.className = 'coverPreview'; picture.alt = `Cover for ${context.serial}`;
  picture.title = 'View full cover'; picture.onclick = async () => { try { const image = await invoke<string | null>('artwork_lookup', { root: artworkRoot, platform: context.platform, variant: variant(), serial: context.serial, thumbnail: false, manualOnly: !settings.preferLocal && context.platform !== 'ps3' });
    if (image) { el<HTMLImageElement>('fullCover').src = image; el<HTMLDialogElement>('coverDetail').showModal(); }
  } catch (error) { message.textContent = String(error); } };
  const message = document.createElement('span'); message.textContent = 'Checking local artwork…';
  const controls = document.createElement('div'); controls.className = 'coverControls';
  const replace = document.createElement('button'); replace.textContent = 'Replace artwork';
  const remove = document.createElement('button'); remove.textContent = 'Remove cached artwork';
  controls.append(replace, remove); host.append(picture, message, controls);
  const defaultVariant = () => context.platform === 'ps3' ? 'covers' : 'default';
  const variant = () => settings.cover3d && context.platform !== 'ps3' ? '3d' : defaultVariant();
  const refresh = async (download: boolean) => {
    try {
      let image = await invoke<string | null>('artwork_lookup', { root: artworkRoot, platform: context.platform, variant: variant(), serial: context.serial, thumbnail: true, manualOnly: !settings.preferLocal && context.platform !== 'ps3' });
      if (!image && download && context.platform === 'ps3') {
        message.textContent = 'Checking GameTDB…';
        image = await invoke<string | null>('artwork_download_ps3', { root: artworkRoot, titleId: context.serial });
        void artworkStats();
      }
      if (host.dataset.key !== key) return;
      picture.hidden = !image; if (image) picture.src = image; else picture.removeAttribute('src');
      if (hostId === 'gameArtwork') el<HTMLElement>('coverPlaceholder').hidden = !!image;
      message.textContent = image ? '' : 'No cover available';
    } catch (error) { if (host.dataset.key === key) message.textContent = `Artwork unavailable: ${error}`; }
  };
  replace.onclick = async () => { const path = await open({ multiple: false, filters: [{ name: 'Artwork image', extensions: ['jpg', 'jpeg', 'png', 'webp'] }] });
    if (typeof path !== 'string') return;
    try { await invoke('artwork_replace', { root: artworkRoot, platform: context.platform, variant: defaultVariant(), serial: context.serial, source: path }); await refresh(false); await artworkStats(); }
    catch (error) { message.textContent = String(error); }
  };
  remove.onclick = async () => { try { await invoke('artwork_remove', { root: artworkRoot, platform: context.platform, variant: defaultVariant(), serial: context.serial }); await refresh(false); await artworkStats(); }
    catch (error) { message.textContent = String(error); } };
  void refresh(fetchPs3);
}
input('artworkDir').value = artworkRoot;
void (async () => { if (!artworkRoot) { artworkRoot = await invoke<string>('artwork_default_dir'); input('artworkDir').value = artworkRoot; } await artworkStats();
  for (const [id, context] of Object.entries(artContexts)) if (context) void showArtwork(id, context, false);
})();
el<HTMLButtonElement>('browseArtworkDir').onclick = async () => { const path = await open({ directory: true, multiple: false }); if (typeof path !== 'string') return;
  artworkRoot = path; localStorage.setItem('artworkRoot', path); input('artworkDir').value = path; await artworkStats();
  input('settingsArtDir').value = path;
  for (const [id, context] of Object.entries(artContexts)) if (context) void showArtwork(id, context, false);
};
el<HTMLButtonElement>('artworkProvider').onclick = () => { void openUrl('https://www.gametdb.com/PS3'); };
el<HTMLButtonElement>('closeCoverDetail').onclick = () => { el<HTMLDialogElement>('coverDetail').close(); el<HTMLImageElement>('fullCover').removeAttribute('src'); };
const settingIds: Record<keyof Settings, string> = { detect: 'settingDetect', panel: 'settingPanel', region: 'settingRegion', artwork: 'settingArtwork', cover3d: 'settingCover3d', download: 'settingDownload', preferLocal: 'settingPreferLocal', cache: 'settingCache' };
function saveSettings() {
  for (const key of Object.keys(settingIds) as (keyof Settings)[]) settings[key] = input(settingIds[key]).checked;
  localStorage.setItem('gameSettings', JSON.stringify(settings));
  renderGame();
  for (const [id, context] of Object.entries(artContexts)) if (id !== 'gameArtwork' && context) void showArtwork(id, context, false);
}
for (const [key, id] of Object.entries(settingIds) as [keyof Settings, string][]) {
  input(id).checked = settings[key]; input(id).onchange = saveSettings;
}
el<HTMLButtonElement>('settingsBrowseArt').onclick = () => el<HTMLButtonElement>('browseArtworkDir').click();
el<HTMLButtonElement>('downloadArt').onclick = () => {
  const game = gameStates[lastWorkMode];
  if (!settings.artwork || !settings.cache) { text('settingsArtSize', 'Enable artwork and caching first.'); return; }
  if (game?.platform !== 'PlayStation 3' || !game.artworkId) { text('settingsArtSize', 'Automatic downloads currently support identified PS3 games.'); return; }
  void showArtwork('gameArtwork', { platform: 'ps3', serial: game.artworkId }, true);
  text('settingsArtSize', 'Checking GameTDB for this game…');
};
el<HTMLButtonElement>('clearArt').onclick = async () => {
  if (!await ask('Remove downloaded PS3 covers and your manual artwork replacements? The separate PS1/PS2 cover collection will stay intact.', { title: 'Clear artwork cache', kind: 'warning' })) return;
  try { const removed = await invoke<number>('artwork_clear_cache', { root: artworkRoot });
    text('settingsArtSize', `Removed ${removed} cached files.`); await artworkStats(); renderGame();
  } catch (error) { text('settingsArtSize', `Could not clear cache: ${error}`); }
};
el<HTMLButtonElement>('saveManualGame').onclick = () => {
  const game = gameStates[mode]; if (!game) return;
  const title = input('manualTitle').value.trim();
  const platform = input('manualPlatform').value;
  setGame(mode, { ...game, title: title || game.title, platform: platform || game.platform });
  el<HTMLDetailsElement>('manualGame').open = false;
};
renderGame();

function log(message: string) {
  const pane = el<HTMLPreElement>('log');
  pane.textContent += `${new Date().toLocaleTimeString()}  ${message}\n`;
  pane.scrollTop = pane.scrollHeight;
}
function setStatus(value: string) { text('status', value); }
type CollectionPlatform = 'PS1' | 'PS2' | 'PS3';
type CollectionInput = { path: string; media_path: string; identity: string; platform: CollectionPlatform; format: string; title?: string; serial?: string; disc_number?: number; files: [string, number][] };
type BannerMode = 'automatic' | 'artwork' | 'accent';
type DraftGame = { title: string; expanded?: boolean; artwork?: BannerMode; platform: CollectionPlatform; discs: { path: string; bin: string | null; info: CollectionInput }[] };
type CollectionFile = { name: string; bytes: number; sha256: string };
type CollectionInfo = {
  name: string; original_bytes: number; archive_bytes: number; deduplicated_bytes: number;
  games: { title: string; platform: CollectionPlatform; discs: { format: string; serial?: string; disc_number?: number; files: CollectionFile[] }[] }[];
};
type CollectionTarget = 'extract' | 'verify';
type CertificateSpan = { text: string; class: string };
const collectionGames: DraftGame[] = [];
const collectionInfo: Record<CollectionTarget, CollectionInfo | null> = { extract: null, verify: null };
let displayedCollection: { path: string; info: CollectionInfo; games: DraftGame[] } | null = null;
let collectionViewRequest = 0;
let lastCollectionOutput: string | null = null;
let certificatePath: string | null = null;
let certificateArchive: string | null = null;

function updateCollectionButtons() {
  el<HTMLButtonElement>('collectionCompress').disabled = busy || !input('collectionName').value.trim()
    || !collectionGames.length || collectionGames.some(game => !game.title.trim());
  el<HTMLButtonElement>('collectionAdd').disabled = busy;
  el<HTMLButtonElement>('collectionBrowse').disabled = busy;
  el<HTMLButtonElement>('collectionPreview').disabled = busy;
  for (const id of ['collectionOpen', 'collectionShowDraft', 'collectionExtractAll', 'collectionVerifyAll', 'collectionViewOutput']) {
    el<HTMLButtonElement>(id).disabled = busy;
  }
  el('collectionGames').querySelectorAll<HTMLSelectElement>('select').forEach(control => { control.disabled = busy; });
  for (const id of ['collectionName', 'collectionPath', 'collectionCert', 'collectionCertPassword']) input(id).disabled = busy;
  el<HTMLSelectElement>('collectionCertMode').disabled = busy || !input('collectionCert').checked;
  el('collectionGames').querySelectorAll<HTMLInputElement | HTMLButtonElement>('input,button')
    .forEach(control => { control.disabled = busy; });
  el<HTMLButtonElement>('browseCert').disabled = busy;
  el<HTMLButtonElement>('saveCert').disabled = busy;
  el<HTMLButtonElement>('certCompare').disabled = busy || !certificateArchive;
  el<HTMLButtonElement>('certRead').disabled = busy;
}

function updateButtons() {
  updateCollectionButtons();
  el<HTMLButtonElement>('identifyPs1z').disabled = busy || ps1zPaths.length === 0;
  const blocked = busy || ps1zPaths.length < 2 || !input('ps1zTitle').value.trim();
  el<HTMLButtonElement>('makePs1z').disabled = blocked;
  el<HTMLButtonElement>('exportPs1Manifest').disabled = blocked;
  for (const id of ['choosePs1z', 'signPs1z', 'clearPs1zKey']) el<HTMLButtonElement>(id).disabled = busy;
  el<HTMLFieldSetElement>('ps1zOrder').disabled = busy;

  el<HTMLButtonElement>('doCompress').disabled = busy || !source || source.bin_file_count !== 1 || !input('pxOutput').value;
  el<HTMLButtonElement>('browseBin').disabled = busy || !input('cuePath').value;
  el<HTMLButtonElement>('doExtract').disabled = busy || (!extractInfo && !extractChd && !extractPs3 && !extractPs1z && !collectionInfo.extract) || !input('extractDir').value;
  el<HTMLButtonElement>('doVerify').disabled = busy || (!verifyInfo && !verifyChd && !verifyPs3 && !verifyPs1z && !collectionInfo.verify);
  el<HTMLButtonElement>('doPs2Compress').disabled = busy || !ps2Source || ps2Source.format === 'CHD' || ps2Source.platform === 'PlayStation' || !input('ps2Output').value;
  el<HTMLButtonElement>('doPs3Compress').disabled = busy || !ps3Source || !input('ps3Output').value;
  el<HTMLButtonElement>('doPs2Batch').disabled = busy;
  el<HTMLSelectElement>('ps2Format').disabled = busy || ps2Source?.format !== 'ISO' || ps2Source.platform !== 'PlayStation 2';
  document.querySelectorAll<HTMLButtonElement>('.modebar button[data-mode]').forEach(button => button.disabled = busy);
}
function clearResult() {
  el<HTMLElement>('result').hidden = true;
  el<HTMLElement>('result').replaceChildren();
  el<HTMLElement>('resultActions').hidden = true;
}
function setMode(next: Mode) {
  if (mode === 'collection' && next !== 'collection') collectionViewRequest++;
  mode = next;
  if (next !== 'settings' && next !== 'collection') lastWorkMode = next;
  for (const name of ['compress', 'collection', 'extract', 'verify', 'settings'] as Mode[]) {
    el<HTMLElement>(`${name}Pane`).hidden = name !== next || (name === 'compress' && activeSource !== 'ps1');
    document.querySelector<HTMLButtonElement>(`[data-mode="${name}"]`)!.classList.toggle('selected', name === next);
  }
  el<HTMLElement>('workspace').hidden = next === 'settings' || next === 'collection';
  if (next === 'settings') { input('settingsArtDir').value = artworkRoot; void artworkStats(); }
  el<HTMLElement>('ps2Pane').hidden = next !== 'compress' || activeSource !== 'ps2';
  el<HTMLElement>('ps3Pane').hidden = next !== 'compress' || activeSource !== 'ps3';
  clearResult();
  setStatus('Ready');
  updateButtons();
  if (next === 'collection') renderCollectionDraft();
  renderGame();
}
function showResult(message: string, isError = false) {
  const result = el<HTMLElement>('result');
  result.hidden = false;
  result.classList.toggle('error', isError);
  result.textContent = message;
}

async function loadCue(path: string, selectedBin: string | null = null) {
  activeSource = 'ps1'; ps2Source = null; setMode('compress');
  void showArtwork('ps1Artwork', null);
  const loadId = ++cueLoadId;
  if (input('cuePath').value !== path) {
    input('title').value = '';
    input('discNumber').value = '';
  }
  source = null;
  manualBinPath = selectedBin;
  input('cuePath').value = path;
  input('binPath').value = selectedBin || '';
  text('sourceSummary', 'Inspecting CUE…');
  setGame('compress', null);
  clearResult();
  updateButtons();
  try {
    const inspected = await invoke<Source>('inspect_cue', { path, binPath: selectedBin });
    if (loadId !== cueLoadId) return;
    source = inspected;
    input('binPath').value = source.bin_file_count === 1 ? source.bin_path : `${source.bin_file_count} BIN files referenced by the CUE`;
    input('pxOutput').value = path.replace(/\.cue$/i, '.px1');
    const rows: [string, string][] = [
      ['Platform:', known(source.disc.platform)], ['Serial:', known(source.disc.serial)],
      ['Region:', known(source.disc.region)], ['Image size:', size(source.bin_size)],
      ['Tracks:', `${source.data_track_count} data / ${source.track_count} total`],
      ['Disc files:', `${source.bin_file_count} BIN, 1 CUE`],
      ['Disc:', discFor(source.disc.serial, source.disc.disc_number) ?? 'Unknown'],
      source.bin_file_count === 1 ? ['Estimated PX1 space:', `up to ${size(source.bin_size + source.cue_size + 16 * 1024 * 1024)}`] : ['Compression:', 'Use Collection (.pclz) for this multi-BIN disc']
    ];
    if (source.bin_file_count === 1 && base(source.bin_path) !== source.referenced_bin_name) {
      rows.push(['Restored BIN name:', source.referenced_bin_name]);
    }
    el<HTMLElement>('sourceSummary').innerHTML = properties(rows);
    void showArtwork('ps1Artwork', source.disc.serial ? { platform: 'ps1', serial: source.disc.serial } : null);
    setGame('compress', settings.detect ? { title: source.disc.title || titleFor(source.disc.serial), platform: source.disc.platform, serial: source.disc.serial, region: regionFor(source.disc.serial, source.disc.region), disc: discFor(source.disc.serial, source.disc.disc_number), format: 'BIN/CUE · CD-ROM', bytes: source.bin_size + source.cue_size, artworkId: source.disc.serial } : { format: 'BIN/CUE · CD-ROM', bytes: source.bin_size + source.cue_size });
    setStatus(`Loaded ${base(path)}`);
    log(`Loaded ${base(path)}; located ${base(source.bin_path)} (${source.bin_size} bytes)`);
  } catch (error) {
    if (loadId !== cueLoadId) return;
    text('sourceSummary', String(error));
    setStatus('CUE could not be loaded');
    log(`CUE error: ${error}`);
  }
  updateButtons();
}

async function loadPx1(path: string, target: 'extract' | 'verify') {
  void showArtwork(target === 'extract' ? 'extractArtwork' : 'verifyArtwork', null);
  const loadId = target === 'extract' ? ++extractLoadId : ++verifyLoadId;
  input(target === 'extract' ? 'extractPath' : 'verifyPath').value = path;
  if (target === 'extract') { extractInfo = null; extractChd = null; extractPs3 = null; } else { verifyInfo = null; verifyChd = null; verifyPs3 = null; }
  const summary = el<HTMLElement>(target === 'extract' ? 'extractSummary' : 'verifySummary');
  summary.textContent = 'Inspecting PX1…';
  setGame(target, null);
  clearResult();
  updateButtons();
  try {
    const info = await invoke<PxInfo>('inspect_px1', { path });
    if (loadId !== (target === 'extract' ? extractLoadId : verifyLoadId)) return;
    if (target === 'extract') { extractInfo = info; input('extractDir').value = parent(path); }
    else verifyInfo = info;
    const manifest = info.manifest;
    const rows: [string, string][] = target === 'verify' ? [
      ['Platform:', known(manifest.disc.platform)], ['Serial:', known(manifest.disc.serial)],
      ['Original size:', size(manifest.bin.size + manifest.cue.size)], ['PX1 size:', size(info.px1_size)]
    ] : [
      ['Platform:', known(manifest.disc.platform)], ['Media:', known(manifest.disc.media)],
      ['Serial:', known(manifest.disc.serial)],
      ['Region:', known(manifest.disc.region)], ['Title:', known(manifest.disc.title)],
      ['Disc:', known(manifest.disc.disc_number)],
      ['Original size:', size(manifest.bin.size + manifest.cue.size)], ['PX1 size:', size(info.px1_size)],
      ['Compression:', compressionName(manifest)],
      ['Restored files:', `${manifest.bin.name}, ${manifest.cue.name}`]
    ];
    summary.innerHTML = properties(rows) + `<details class="technical"><summary>Technical details</summary>${properties([
      ['Created:', manifest.created_utc], ['Format:', `PX1 v${manifest.format_version}.${manifest.format_minor ?? 0}`],
      ['Region:', known(manifest.disc.region)], ['Title:', known(manifest.disc.title)],
      ['Disc:', known(manifest.disc.disc_number)], ['Compression:', compressionName(manifest)],
      ['Restored files:', `${manifest.bin.name}, ${manifest.cue.name}`],
      ...(manifest.bin.source_name ? [['Source BIN label:', manifest.bin.source_name] as [string, string]] : []),
      ['Volume ID:', known(manifest.disc.volume_id)], ['Boot executable:', known(manifest.disc.boot_executable)],
      ['BIN SHA-256:', manifest.bin.sha256], ['CUE SHA-256:', manifest.cue.sha256],
      ['Container SHA-256:', info.container_sha256]
    ])}<p>Stored hashes; run Verify to check them.</p></details>`;
    void showArtwork(target === 'extract' ? 'extractArtwork' : 'verifyArtwork', manifest.disc.serial ? { platform: 'ps1', serial: manifest.disc.serial } : null);
    setGame(target, settings.detect ? { title: manifest.disc.title || titleFor(manifest.disc.serial), platform: manifest.disc.platform, serial: manifest.disc.serial, region: regionFor(manifest.disc.serial, manifest.disc.region), disc: discFor(manifest.disc.serial, manifest.disc.disc_number), format: 'PX1 (BIN/CUE)', bytes: manifest.bin.size + manifest.cue.size, artworkId: manifest.disc.serial } : { format: 'PX1', bytes: manifest.bin.size + manifest.cue.size });
    setStatus(`Loaded ${base(path)}`);
    log(`Loaded ${base(path)} (${info.px1_size} bytes)`);
  } catch (error) {
    if (loadId !== (target === 'extract' ? extractLoadId : verifyLoadId)) return;
    summary.textContent = String(error);
    setStatus('PX1 could not be loaded');
    log(`PX1 error: ${error}`);
  }
  updateButtons();
}

async function run<T>(name: string, args: Record<string, unknown>, success: (report: T) => void | Promise<void>) {
  busy = true;
  clearResult();
  el<HTMLElement>('activity').hidden = false;
  el<HTMLButtonElement>('cancel').hidden = name.endsWith('_ps2');
  el<HTMLProgressElement>('progress').value = 0;
  text('activityTitle', name.endsWith('_ps2') ? 'Running chdman and checking restored hashes…' : name.endsWith('_ps3') ? 'Streaming PS3 ISO and checking SHA-256…' : 'Starting…');
  text('jobNumbers', '');
  setStatus('Starting…');
  updateButtons();
  log(`${name.replace('_', ' ')} started`);
  try {
    const report = await invoke<T>(name, args);
    await success(report);
    log(`${name.replace('_', ' ')} completed successfully`);
  } catch (error) {
    setStatus('Operation failed');
    showResult(String(error), true);
    log(`Failed: ${error}`);
  } finally {
    busy = false;
    el<HTMLElement>('activity').hidden = true;
    updateButtons();
  }
}

document.querySelectorAll<HTMLButtonElement>('.modebar button[data-mode]').forEach(button => button.onclick = () => setMode(button.dataset.mode as Mode));
async function loadDisc(path: string) {
  const selectionId = ++discSelectionId;
  ++cueLoadId; ++ps2LoadId; ++ps3LoadId;
  if (/\.cue$/i.test(path)) {
    try {
      const linkedIso = await invoke<string | null>('resolve_ps3_cue', { path });
      if (selectionId !== discSelectionId) return;
      if (linkedIso) { await loadPs3(linkedIso, path); return; }
    } catch (error) { if (selectionId === discSelectionId) log(`CUE/ISO link: ${error}`); }
    try {
      const disc = await invoke<Ps2Source>('inspect_ps2', { path, binPath: null });
      if (selectionId !== discSelectionId) return;
      if (disc.platform === 'PlayStation') { await loadCue(path); return; }
      await loadPs2(path); return;
    } catch { if (selectionId === discSelectionId) await loadCue(path); return; }
  }
  if (/\.iso$/i.test(path)) {
    try { await invoke<Ps3Info>('inspect_ps3', { path }); if (selectionId === discSelectionId) await loadPs3(path); }
    catch { if (selectionId === discSelectionId) await loadPs2(path); }
    return;
  }
  if (/\.chd$/i.test(path)) { setMode('extract'); await loadArchive(path, 'extract'); }
  if (/\.ps[23]z$/i.test(path)) { setMode('extract'); await loadArchive(path, 'extract'); }
}
el<HTMLButtonElement>('browseCue').onclick = async () => { const path = await open({ multiple: false, filters: [{ name: 'Disc image', extensions: ['cue', 'iso'] }] }); if (typeof path === 'string') await loadDisc(path); };
el<HTMLButtonElement>('browseBin').onclick = async () => {
  const cuePath = input('cuePath').value;
  if (!cuePath) return;
  const path = await open({ multiple: false, filters: [{ name: 'BIN image', extensions: ['bin'] }] });
  if (typeof path === 'string') {
    try {
      const disc = await invoke<Ps2Source>('inspect_ps2', { path: cuePath, binPath: path });
      if (disc.platform === 'PlayStation 2') { await loadPs2(cuePath, path); return; }
    } catch { /* Show the existing PX1 import error below. */ }
    await loadCue(cuePath, path);
  }
};
el<HTMLButtonElement>('browseOutput').onclick = async () => { const path = await save({ defaultPath: input('pxOutput').value || undefined, filters: [{ name: 'PX1 disc', extensions: ['px1'] }] }); if (path) { input('pxOutput').value = path; updateButtons(); } };
function signatureText(manifest: Ps1zManifest) {
  return manifest.public_key ? `Valid signature · signer untrusted · ${manifest.public_key}` : 'Unsigned .2rt certificate';
}

function renderPs1zOrder() {
  const list = el<HTMLOListElement>('ps1zDiscs');
  list.replaceChildren();
  ps1zPaths.forEach((path, index) => {
    const item = document.createElement('li');
    const match = ps1zMatches.get(path);
    item.textContent = match ? `${match} — ${path}` : path;
    for (const [delta, label] of [[-1, 'Up'], [1, 'Down']] as const) {
      const button = document.createElement('button');
      button.textContent = label;
      const next = index + delta;
      button.disabled = next < 0 || next >= ps1zPaths.length;
      button.onclick = () => {
        [ps1zPaths[index], ps1zPaths[next]] = [ps1zPaths[next], ps1zPaths[index]];
        renderPs1zOrder();
      };
      item.append(' ', button);
    }
    list.append(item);
  });
  updateButtons();
}

el<HTMLButtonElement>('choosePs1z').onclick = async () => {
  const paths = await open({ multiple: true, filters: [{ name: 'PS1 disc CUE', extensions: ['cue'] }] });
  if (!Array.isArray(paths)) return;
  ps1zPaths = paths;
  renderPs1zOrder();
};
el<HTMLButtonElement>('identifyPs1z').onclick = () => {
  const paths = [...ps1zPaths];
  void run<{ title?: string; serial?: string; disc_number?: number; source: string }[]>('identify_ps1_discs', { paths }, matches => {
    matches.forEach((match, index) => ps1zMatches.set(paths[index], [match.title, match.serial, match.source].filter(Boolean).join(' | ')));
    renderPs1zOrder();
    setStatus(`Matched ${matches.filter(match => match.title || match.serial).length} of ${paths.length} disc hashes`);
  });
};
el<HTMLButtonElement>('signPs1z').onclick = async () => {
  const path = await open({ multiple: false });
  if (typeof path !== 'string') return;
  ps1zKey = path;
  text('signPs1z', 'Change signing key');
  el<HTMLButtonElement>('clearPs1zKey').hidden = false;
};
el<HTMLButtonElement>('clearPs1zKey').onclick = () => {
  ps1zKey = null;
  text('signPs1z', 'Choose signing key');
  el<HTMLButtonElement>('clearPs1zKey').hidden = true;
};
input('ps1zTitle').oninput = updateButtons;
el<HTMLButtonElement>('exportPs1Manifest').onclick = async () => {
  const title = input('ps1zTitle').value.trim();
  const filename = title.replace(/[\\/:*?"<>|]/g, '_') + '.2rt';
  const selected = await save({
    defaultPath: parent(ps1zPaths[0]).replace(/[\\/]$/, '') + '\\' + filename,
    filters: [{ name: 'Sudo Manager multi-disc manifest', extensions: ['2rt'] }]
  });
  if (!selected) return;
  const outputPath = /\.2rt$/i.test(selected) ? selected : selected + '.2rt';
  void run<Ps1zManifest>('export_ps1_manifest', { paths: ps1zPaths, outputPath, title, signingKey: ps1zKey }, manifest => {
    setStatus('Multi-disc .2rt exported');
    showResult(`${manifest.discs.length} discs recorded · ${signatureText(manifest)}`);
    lastOutput = outputPath;
    el('resultActions').hidden = false;
    el('verifyResult').hidden = true;
  });
};
el<HTMLButtonElement>('makePs1z').onclick = async () => {
  const title = input('ps1zTitle').value.trim();
  const saved = await save({ defaultPath: title.replace(/[\\/:*?"<>|]/g, '_') + '.ps1z', filters: [{ name: 'PS1Z archive', extensions: ['ps1z'] }] });
  if (!saved) return;
  const outputPath = /\.ps1z$/i.test(saved) ? saved : saved + '.ps1z';
  void run<Ps1zManifest>('compress_ps1z', { paths: ps1zPaths, outputPath, title, signingKey: ps1zKey }, manifest => {
    setStatus('PS1Z created and verified');
    showResult(`${manifest.discs.length} discs verified. ${signatureText(manifest)}`);
    lastOutput = outputPath;
    el<HTMLElement>('resultActions').hidden = false;
    el<HTMLButtonElement>('verifyResult').hidden = false;
    text('verifyResult', 'Verify PS1Z');
  });
};

const bannerModes: Record<BannerMode, string> = { automatic: 'Automatic', artwork: 'Artwork', accent: 'Accent' };
const collectionArtMode = el<HTMLSelectElement>('collectionArtMode');
const savedBannerMode = localStorage.getItem('collectionArtMode');
collectionArtMode.value = savedBannerMode && Object.hasOwn(bannerModes, savedBannerMode) ? savedBannerMode : 'automatic';
collectionArtMode.onchange = () => localStorage.setItem('collectionArtMode', collectionArtMode.value);
let collectionCertificate: { path: string; archive: string } | null = null;
type BannerArt = { cover: string | null; accent: string | null; background: string | null };
const bannerCovers = new Map<string, Promise<Pick<BannerArt, 'cover' | 'accent'>>>();
const bannerBackgrounds = new Map<string, Promise<string | null>>();
const bannerTasks = new WeakMap<Element, () => void>();
const bannerObserver = new IntersectionObserver(entries => {
  for (const entry of entries) if (entry.isIntersecting) {
    bannerObserver.unobserve(entry.target);
    bannerTasks.get(entry.target)?.();
  }
}, { root: el('collectionGames'), rootMargin: '100px' });

async function coverAccent(cover: string | null) {
  if (!cover) return { cover: null, accent: null };
  const picture = new Image();
  picture.src = cover;
  await picture.decode();
  const preview = document.createElement('canvas');
  const scale = Math.min(1, 96 / Math.max(picture.naturalWidth, picture.naturalHeight));
  preview.width = Math.max(1, Math.round(picture.naturalWidth * scale));
  preview.height = Math.max(1, Math.round(picture.naturalHeight * scale));
  const ctx = preview.getContext('2d', { willReadFrequently: true });
  if (!ctx) return { cover, accent: null };
  ctx.drawImage(picture, 0, 0, preview.width, preview.height);
  const pixels = ctx.getImageData(0, 0, preview.width, preview.height).data;
  const colors = new Map<number, { weight: number; rgb: number[] }>();
  for (let i = 0; i < pixels.length; i += 4) {
    const r = pixels[i], g = pixels[i + 1], b = pixels[i + 2];
    const high = Math.max(r, g, b), low = Math.min(r, g, b);
    if (pixels[i + 3] < 180 || high < 35 || high - low < 24) continue;
    const key = (r >> 5) * 64 + (g >> 5) * 8 + (b >> 5);
    const current = colors.get(key) ?? { weight: 0, rgb: [0, 0, 0] };
    current.weight++;
    current.rgb[0] += r; current.rgb[1] += g; current.rgb[2] += b;
    colors.set(key, current);
  }
  let dominant: { weight: number; rgb: number[] } | undefined;
  for (const sample of colors.values()) if (!dominant || sample.weight > dominant.weight) dominant = sample;
  const weight = dominant?.weight ?? 1;
  const accent = dominant ? `rgb(${dominant.rgb.map(channel => Math.round(26 + channel / weight * 0.22)).join(', ')})` : null;
  return { cover: preview.toDataURL('image/webp', 0.82), accent };
}

function collectionBannerArt(game: DraftGame, presentation: BannerMode): Promise<BannerArt> | null {
  const serial = game.discs.find(disc => disc.info.serial)?.info.serial;
  if (!settings.artwork || !settings.detect || !serial || !artworkRoot) return null;
  const platform = game.platform.toLowerCase();
  const variant = game.platform === 'PS3' ? 'covers' : settings.cover3d ? '3d' : 'default';
  const manualOnly = !settings.preferLocal && game.platform !== 'PS3';
  const landscape = presentation !== 'accent' && settings.preferLocal;
  const common = { root: artworkRoot, platform, serial };
  const key = JSON.stringify([artworkRoot, platform, serial, variant, manualOnly]);
  let cover = bannerCovers.get(key);
  if (!cover) {
    cover = invoke<string | null>('artwork_lookup', { ...common, variant, thumbnail: true, manualOnly })
      .then(coverAccent).catch(() => ({ cover: null, accent: null }));
    if (bannerCovers.size >= 128) bannerCovers.delete(bannerCovers.keys().next().value!);
    bannerCovers.set(key, cover);
  }
  const backgroundKey = JSON.stringify([artworkRoot, platform, serial]);
  let background = landscape ? bannerBackgrounds.get(backgroundKey) : undefined;
  if (landscape && !background) {
    background = invoke<string | null>('collection_background', common).catch(() => null);
    if (bannerBackgrounds.size >= 128) bannerBackgrounds.delete(bannerBackgrounds.keys().next().value!);
    bannerBackgrounds.set(backgroundKey, background);
  }
  return Promise.all([cover, background]).then(([cover, background]) => ({ ...cover, background: background ?? null }));
}

function gameButton(label: string, action: () => void) {
  const button = document.createElement('button');
  button.textContent = label;
  button.onclick = action;
  return button;
}

function renderCollectionDraft() {
  const viewing = displayedCollection;
  const games = viewing?.games ?? collectionGames;
  const host = el('collectionGames');
  for (const id of ['collectionDraftToolbar', 'collectionOutput']) el(id).hidden = Boolean(viewing);
  for (const id of ['collectionShowDraft', 'collectionExtractAll', 'collectionVerifyAll', 'collectionArchiveHeader']) {
    el(id).hidden = !viewing;
  }
  if (viewing) {
    const title = Object.assign(document.createElement('strong'), { textContent: viewing.info.name });
    const location = Object.assign(document.createElement('span'), { textContent: viewing.path });
    el('collectionArchiveHeader').replaceChildren(title, location);
    el('collectionResults').hidden = true;
  } else {
    el('collectionResults').hidden = !el('collectionResults').textContent;
  }
  const scroll = host.scrollTop;
  bannerObserver.disconnect();
  host.replaceChildren();
  for (const [gameIndex, game] of games.entries()) {
    const platform = game.platform;
    const row = document.createElement('article');
    const banner = document.createElement('div');
    banner.className = 'collectionBanner';
    const toggle = document.createElement('button');
    toggle.className = 'collectionBannerMain';
    toggle.setAttribute('aria-expanded', String(!!game.expanded));
    const thumb = document.createElement('span');
    thumb.className = 'collectionThumb';
    thumb.textContent = platform;
    const copy = document.createElement('span');
    copy.className = 'collectionBannerCopy';
    const title = document.createElement('strong');
    title.textContent = game.title;
    title.title = game.title;
    const sub = document.createElement('span');
    const formats = [...new Set(game.discs.map(disc => disc.info.format))].join(', ');
    sub.textContent = `${platform} · ${game.discs.length} ${game.discs.length === 1 ? 'disc' : 'discs'} · ${formats}`;
    copy.append(title, sub);
    const bytes = game.discs.reduce((sum, disc) => sum + disc.info.files.reduce((acc, [, bytes]) => acc + bytes, 0), 0);
    const status = document.createElement('span');
    status.className = 'collectionBannerStatus';
    status.append(Object.assign(document.createElement('strong'), { textContent: size(bytes) }),
      Object.assign(document.createElement('span'), { textContent: viewing ? 'Archived' : 'Input checked' }));
    const chevron = document.createElement('span');
    chevron.setAttribute('aria-hidden', 'true');
    chevron.textContent = game.expanded ? '⌃' : '⌄';
    toggle.append(thumb, copy, status, chevron);
    const media = document.createElement('div');
    media.className = 'collectionMedia';
    media.hidden = !game.expanded;
    toggle.onclick = () => {
      game.expanded = !game.expanded;
      toggle.setAttribute('aria-expanded', String(game.expanded));
      chevron.textContent = game.expanded ? '⌃' : '⌄';
      media.hidden = !game.expanded;
    };
    if (viewing) {
      banner.append(toggle, gameButton('Extract', () => void sendCollectionTo('extract', { game: gameIndex })),
        gameButton('Verify', () => void sendCollectionTo('verify', { game: gameIndex })));
    } else {
      const menu = document.createElement('details');
      menu.className = 'collectionMenu';
      const trigger = document.createElement('summary');
      trigger.textContent = '···';
      trigger.setAttribute('aria-label', `Manage ${game.title}`);
      const actions = document.createElement('div');
      const rename = gameButton('Rename game', () => {
        menu.open = false;
        const existing = row.querySelector<HTMLInputElement>('.collectionRename input');
        if (existing) { existing.select(); return; }
        const edit = document.createElement('input');
        edit.value = game.title;
        edit.maxLength = 120;
        edit.setAttribute('aria-label', 'Game title');
        const finish = (save: boolean) => {
          if (!edit.isConnected) return;
          if (save && edit.value.trim()) game.title = edit.value.trim();
          renameRow.remove();
          title.textContent = game.title;
          title.title = game.title;
          trigger.setAttribute('aria-label', `Manage ${game.title}`);
        };
        edit.onkeydown = event => {
          if (event.key === 'Enter') finish(true);
          if (event.key === 'Escape') finish(false);
        };
        const renameRow = document.createElement('div');
        renameRow.className = 'collectionRename';
        renameRow.append(edit, gameButton('Save name', () => finish(true)), gameButton('Cancel', () => finish(false)));
        row.insertBefore(renameRow, media);
        edit.select();
      });
      const inspect = gameButton('Inspect game files', () => { menu.open = false; if (!game.expanded) toggle.click(); media.scrollIntoView({ block: 'nearest' }); });
      const art = document.createElement('select');
      art.setAttribute('aria-label', 'Change artwork presentation');
      art.add(new Option('Use Settings artwork mode', ''));
      for (const [key, label] of Object.entries(bannerModes)) art.add(new Option(label, key));
      art.value = game.artwork ?? '';
      art.hidden = !settings.artwork || !settings.detect || !game.discs.some(disc => disc.info.serial);
      art.onchange = () => { game.artwork = (art.value || undefined) as BannerMode | undefined; renderCollectionDraft(); };
      actions.append(rename, gameButton('Add discs', () => { menu.open = false; void addCollectionDiscs(game); }), inspect, art,
        gameButton('Remove game', () => { collectionGames.splice(collectionGames.indexOf(game), 1); renderCollectionDraft(); }));
      menu.append(trigger, actions);
      banner.append(toggle, menu);
    }
    game.discs.forEach((disc, index) => {
      const item = document.createElement('div');
      item.className = 'collectionDisc';
      const info = document.createElement('div');
      const discLabel = disc.info.disc_number ? `Disc ${disc.info.disc_number}` : game.discs.length === 1 ? 'Disc' : `Disc ${index + 1}`;
      info.append(Object.assign(document.createElement('strong'), { textContent: `${discLabel} · ${disc.info.format}` }),
        Object.assign(document.createElement('span'), { textContent: viewing ? 'Archived' : 'Input checked' }));
      const files = document.createElement('ul');
      disc.info.files.forEach(([name, bytes], fileIndex) => {
        const role = disc.info.files.length > 1 && fileIndex === 0 ? 'Structure' : discLabel;
        const item = document.createElement('li');
        item.append(Object.assign(document.createElement('strong'), { textContent: role }), ` — ${name} · ${size(bytes)}`);
        const hash = viewing?.info.games[gameIndex].discs[index].files[fileIndex].sha256;
        if (hash) {
          const digest = document.createElement('code');
          digest.className = 'collectionFileHash';
          digest.textContent = `SHA-256 ${hash}`;
          item.append(digest);
          const selection = { game: gameIndex, disc: index, file: fileIndex };
          const actions = document.createElement('span');
          actions.className = 'collectionFileActions';
          for (const [label, target] of [['Extract file', 'extract'], ['Verify file', 'verify']] as const) {
            const action = gameButton(label, () => void sendCollectionTo(target, selection));
            action.setAttribute('aria-label', `${label}: ${name}`);
            actions.append(action);
          }
          item.append(actions);
        }
        files.append(item);
      });
      info.append(files);
      const controls = document.createElement('div');
      if (viewing) {
        controls.append(gameButton('Extract disc', () => void sendCollectionTo('extract', { game: gameIndex, disc: index })),
          gameButton('Verify disc', () => void sendCollectionTo('verify', { game: gameIndex, disc: index })));
      } else {
        for (const [label, delta] of [['Move up', -1], ['Move down', 1]] as const) {
          if (!game.discs[index + delta]) continue;
          controls.append(gameButton(label, () => {
            [game.discs[index], game.discs[index + delta]] = [game.discs[index + delta], game.discs[index]];
            renderCollectionDraft();
          }));
        }
        controls.append(gameButton('Remove disc', () => {
          game.discs.splice(index, 1);
          if (!game.discs.length) collectionGames.splice(collectionGames.indexOf(game), 1);
          renderCollectionDraft();
        }));
      }
      item.append(info, controls);
      media.append(item);
    });
    if (!viewing) media.append(gameButton('Add disc', () => void addCollectionDiscs(game)));
    row.append(banner, media);
    host.append(row);
    const presentation = game.artwork ?? collectionArtMode.value as BannerMode;
    bannerTasks.set(banner, () => {
      void collectionBannerArt(game, presentation)?.then(artwork => {
        if (!banner.isConnected) return;
        if (artwork.cover) {
          const img = new Image();
          img.alt = '';
          img.src = artwork.cover;
          thumb.replaceChildren(img);
        }
        if (artwork.background && presentation !== 'accent') {
          banner.style.setProperty('--collection-landscape', `url("${artwork.background}")`);
          banner.classList.add('hasLandscape');
        } else if (artwork.accent && presentation !== 'artwork') {
          banner.style.setProperty('--collection-accent', artwork.accent);
        }
      });
    });
    bannerObserver.observe(banner);
  }
  if (!games.length) host.append(Object.assign(document.createElement('p'), { className: 'muted', textContent: 'Add a game or disc set to start a collection.' }));
  const discs = games.flatMap(game => game.discs);
  const bytes = discs.reduce((total, disc) => total + disc.info.files.reduce((sum, [, length]) => sum + length, 0), 0);
  const platforms = new Set(games.map(game => game.platform)).size;
  text('collectionTotals', `${games.length} ${games.length === 1 ? 'game' : 'games'} · ${discs.length} ${discs.length === 1 ? 'disc' : 'discs'} · ${platforms} ${platforms === 1 ? 'platform' : 'platforms'} · ${size(bytes)} original`);
  if (viewing) {
    const info = viewing.info;
    el('collectionTotals').append(` · ${size(info.archive_bytes)} compressed · ${info.original_bytes ? (100 * info.archive_bytes / info.original_bytes).toFixed(1) + '%' : '—'} ratio · ${size(info.deduplicated_bytes)} shared · Index checked`);
  }
  host.scrollTop = scroll;
  updateButtons();
}

async function viewCollection(path: string) {
  const request = ++collectionViewRequest;
  clearResult();
  setStatus('Reading collection index…');
  try {
    const info = await invoke<CollectionInfo>('pclz_inspect', { path });
    if (request !== collectionViewRequest || mode !== 'collection') return;
    const games: DraftGame[] = info.games.map(game => ({
      title: game.title, platform: game.platform,
      discs: game.discs.map(disc => ({
        path: disc.files[0].name, bin: null,
        info: {
          path: disc.files[0].name, media_path: disc.files[disc.files.length - 1].name, identity: '',
          platform: game.platform, format: disc.format, serial: disc.serial, disc_number: disc.disc_number, files: disc.files.map(file => [file.name, file.bytes])
        }
      }))
    }));
    displayedCollection = { path, info, games };
    el('collectionGames').scrollTop = 0;
    renderCollectionDraft();
    setStatus('Collection index checked');
  } catch (error) {
    if (request === collectionViewRequest && mode === 'collection') {
      setStatus('Could not open collection');
      showResult(String(error), true);
    }
  }
}

async function sendCollectionTo(target: CollectionTarget, selection: { game?: number; disc?: number; file?: number } = {}) {
  const viewing = displayedCollection;
  if (!viewing) return;
  setMode(target);
  await loadArchive(viewing.path, target);
  if (collectionInfo[target] && input(target === 'extract' ? 'extractPath' : 'verifyPath').value === viewing.path) {
    el<HTMLSelectElement>(`${target}CollectionSelection`).value = JSON.stringify(selection);
  }
}
el<HTMLButtonElement>('collectionOpen').onclick = async () => {
  const path = await open({ multiple: false, filters: [{ name: 'Universal collection', extensions: ['pclz'] }] });
  if (typeof path === 'string') {
    if (/\.2rt\.pclz$/i.test(path)) openCertificate(path, displayedCollection?.path ?? null);
    else await viewCollection(path);
  }
};
el<HTMLButtonElement>('collectionShowDraft').onclick = () => {
  collectionViewRequest++;
  displayedCollection = null;
  clearResult();
  el('collectionGames').scrollTop = 0;
  renderCollectionDraft();
  setStatus('Collection draft');
};
el<HTMLButtonElement>('collectionExtractAll').onclick = () => void sendCollectionTo('extract');
el<HTMLButtonElement>('collectionVerifyAll').onclick = () => void sendCollectionTo('verify');

input('collectionName').oninput = updateButtons;
async function addCollectionDiscs(game?: DraftGame) {
  const paths = await open({ multiple: true, filters: [{ name: 'Game disc images and CUE structures', extensions: ['cue', 'iso', 'bin'] }] });
  if (!Array.isArray(paths) || !paths.length) return;
  clearResult();
  busy = true;
  updateButtons();
  try {
    const pathKey = (path: string) => path.replaceAll('\\', '/').toLowerCase();
    const existing = new Map(collectionGames.flatMap(entry => entry.discs.map((disc, index) =>
      [pathKey(disc.info.identity), { entry, index, disc }] as const)));
    const known = new Set<string>();
    const updates: { entry: DraftGame; index: number; disc: DraftGame['discs'][number] }[] = [];
    const represented = new Set<string>();
    const discovered: { path: string; bin: string | null; info: CollectionInput; order: number }[] = [];
    // Explicit CUE choices take precedence over a scan of the selected raw image.
    const ordered = paths.map((path, order) => ({ path, order }))
      .sort((a, b) => Number(/\.cue$/i.test(b.path)) - Number(/\.cue$/i.test(a.path)));
    for (const selection of ordered) {
      let { path } = selection;
      if (represented.has(pathKey(path))) continue;
      let bin: string | null = null;
      let info: CollectionInput;
      try {
        info = await invoke<CollectionInput>('pclz_input', { path, bin });
      } catch (error) {
        const message = String(error);
        let selectedImage: string | null = null;
        if (message.includes('Referenced BIN is missing')) {
          const replacement = await open({ title: `Locate the BIN for ${base(path)}`, multiple: false,
            filters: [{ name: 'Disc BIN', extensions: ['bin'] }] });
          if (typeof replacement !== 'string') return;
          bin = replacement;
        } else if (message.includes('Select a CUE manually') || message.includes('Select the intended CUE manually')) {
          const cue = await open({ title: `Locate the CUE for ${base(path)}`, multiple: false,
            filters: [{ name: 'Disc structure', extensions: ['cue'] }] });
          if (typeof cue !== 'string') return;
          if (/\.bin$/i.test(path)) bin = path;
          selectedImage = path;
          path = cue;
        } else { throw error; }
        info = await invoke<CollectionInput>('pclz_input', { path, bin });
        if (selectedImage && !bin && pathKey(info.media_path) !== pathKey(selectedImage)) {
          throw new Error('The selected CUE references a different image.');
        }
      }
      represented.add(pathKey(info.media_path));
      const identity = pathKey(info.identity);
      if (known.has(identity)) continue;
      known.add(identity);
      const previous = existing.get(identity);
      const disc = { path: info.path, bin, info };
      if (previous) {
        if (info.files.length > previous.disc.info.files.length) {
          updates.push({ entry: previous.entry, index: previous.index, disc });
        }
      } else {
        discovered.push({ ...disc, order: selection.order });
      }
    }
    const discs = discovered.sort((a, b) => a.order - b.order);
    if (game && discs.some(disc => disc.info.platform !== game.platform)) {
      throw new Error('Choose discs for this game’s platform.');
    }
    for (const update of updates) update.entry.discs[update.index] = update.disc;
    if (!discs.length) {
      setStatus(updates.length ? 'Matching structure added to the existing disc.' : 'These discs are already in the collection.');
      return;
    }
    if (game) {
      game.discs.push(...discs);
    } else {
      const groups = new Map<string, DraftGame>();
      discs.forEach(disc => {
        const { platform, title, serial } = disc.info;
        const detected = (title || titleFor(serial))?.replace(/(?:\s+[–-]\s+disc\s+\d+|\s+\(disc\s+\d+\))$/i, '');
        const key = JSON.stringify([platform, detected?.trim().toLowerCase() ?? null]);
        let entry = groups.get(key);
        if (!entry) {
          entry = { title: detected || 'Untitled game', platform, discs: [] };
          groups.set(key, entry);
        }
        entry.discs.push(disc);
      });
      collectionGames.push(...groups.values());
    }
  } catch (error) { showResult(String(error), true); }
  finally { busy = false; renderCollectionDraft(); }
}
el<HTMLButtonElement>('collectionAdd').onclick = () => void addCollectionDiscs();
const collectionCertMode = el<HTMLSelectElement>('collectionCertMode');
function updateCollectionCertificate() {
  input('collectionCertPassword').hidden = !input('collectionCert').checked || collectionCertMode.value !== '2';
  if (input('collectionCertPassword').hidden) input('collectionCertPassword').value = '';
  updateButtons();
}
input('collectionCert').onchange = updateCollectionCertificate;
collectionCertMode.onchange = updateCollectionCertificate;

async function chooseCollectionDestination() {
  const name = input('collectionName').value.trim() || 'Collection';
  const target = await save({ defaultPath: input('collectionPath').value || name.replace(/[\\/:*?"<>|]/g, '_') + '.pclz',
    filters: [{ name: 'Universal collection', extensions: ['pclz'] }] });
  if (target) input('collectionPath').value = /\.pclz$/i.test(target) ? target : target + '.pclz';
  return target;
}
el<HTMLButtonElement>('collectionBrowse').onclick = () => void chooseCollectionDestination();
el<HTMLButtonElement>('collectionViewOutput').onclick = () => { if (lastCollectionOutput) void viewCollection(lastCollectionOutput); };
el<HTMLButtonElement>('collectionPreview').onclick = () => { if (collectionCertificate) openCertificate(collectionCertificate.path, collectionCertificate.archive); };
el<HTMLButtonElement>('collectionCompress').onclick = async () => {
  if (!input('collectionPath').value.trim() && !await chooseCollectionDestination()) return;
  const name = input('collectionName').value.trim();
  const path = input('collectionPath').value.trim();
  if (/\.2rt\.pclz$/i.test(path)) { showResult('Choose an archive filename ending in .pclz.', true); return; }
  const output = /\.pclz$/i.test(path) ? path : path + '.pclz';
  input('collectionPath').value = output;
  const storage = Number(collectionCertMode.value);
  const exportCertificate = input('collectionCert').checked;
  const password = exportCertificate && storage === 2 ? input('collectionCertPassword').value : null;
  if (exportCertificate && storage === 2 && !password) { input('collectionCertPassword').focus(); return; }
  input('collectionCertPassword').value = '';
  collectionCertificate = null;
  lastCollectionOutput = null;
  el('collectionPreview').hidden = true;
  el('collectionViewOutput').hidden = true;
  text('collectionResults', '');
  el('collectionResults').hidden = true;
  const games = collectionGames.map(({ title, platform, discs }) => ({ title, platform, discs: discs.map(({ path, bin }) => ({ path, bin })) }));
  void run<CollectionInfo>('pclz_compress', { name, games, output }, async info => {
    const result = `${base(output)} · ${size(info.archive_bytes)} archive · ${(info.archive_bytes / Math.max(info.original_bytes, 1) * 100).toFixed(1)}% ratio · ${size(info.deduplicated_bytes)} shared source data · Verified`;
    text('collectionResults', result);
    lastCollectionOutput = output;
    el('collectionViewOutput').hidden = false;
    el('collectionResults').hidden = false;
    setStatus('Collection created and verified');
    if (exportCertificate) {
      const certificate = output.replace(/\.pclz$/i, '.2rt.pclz');
      try {
        setStatus('Generating verification certificate…');
        await invoke('pclz_cert_write', { path: output, output: certificate, storage, password });
        collectionCertificate = { path: certificate, archive: output };
        el('collectionPreview').hidden = false;
        setStatus('Collection verified and certificate exported');
      } catch (error) {
        setStatus('Collection verified. Certificate export failed.');
        showResult(String(error), true);
      }
    }
    lastOutput = output;
    el('resultActions').hidden = false;
    el('verifyResult').hidden = false;
    text('verifyResult', 'Open collection in Verify');
  });
};

function renderCollectionArchive(info: CollectionInfo, target: CollectionTarget) {
  const host = el(target === 'extract' ? 'extractSummary' : 'verifySummary');
  host.innerHTML = properties([
    ['Collection:', info.name], ['Games:', String(info.games.length)],
    ['Discs:', String(info.games.reduce((total, game) => total + game.discs.length, 0))],
    ['Original:', size(info.original_bytes)], ['Compressed:', size(info.archive_bytes)],
    ['Ratio:', info.original_bytes ? `${(info.archive_bytes / info.original_bytes * 100).toFixed(1)}%` : '—'],
    ['Deduplicated source data:', size(info.deduplicated_bytes)]
  ]);
  const label = document.createElement('label');
  label.textContent = target === 'extract' ? 'Restore ' : 'Verify ';
  const select = document.createElement('select');
  select.id = `${target}CollectionSelection`;
  select.add(new Option('Entire collection', '{}'));
  for (const platform of ['PS1', 'PS2', 'PS3'] as const) {
    if (!info.games.some(game => game.platform === platform)) continue;
    const group = document.createElement('optgroup');
    group.label = platform;
    group.append(new Option(`All ${platform} games`, JSON.stringify({ platform })));
    info.games.forEach((game, g) => {
      if (game.platform !== platform) return;
      group.append(new Option(game.title, JSON.stringify({ game: g })));
      game.discs.forEach((disc, d) => {
        group.append(new Option(`${game.title} / Disc ${disc.disc_number ?? d + 1}`, JSON.stringify({ game: g, disc: d })));
        disc.files.forEach((file, f) => group.append(new Option(
          `${game.title} / Disc ${disc.disc_number ?? d + 1} / ${file.name}`, JSON.stringify({ game: g, disc: d, file: f })
        )));
      });
    });
    select.append(group);
  }
  label.append(select);
  host.append(label);
}

function processCollection(target: CollectionTarget) {
  const path = input(target === 'extract' ? 'extractPath' : 'verifyPath').value;
  const selection = JSON.parse(el<HTMLSelectElement>(`${target}CollectionSelection`).value);
  const destination = target === 'extract' ? input('extractDir').value : null;
  void run<{ files: number; folder?: string }>('pclz_process', { path, selection, destination }, result => {
    setStatus(`${result.files} original files verified`);
    showResult(result.folder || 'Selected files match their original SHA-256 hashes.');
    if (result.folder) {
      lastOutput = result.folder;
      el('resultActions').hidden = false;
      el('verifyResult').hidden = true;
    }
  });
}

function openCertificate(path: string, archive = collectionInfo.verify ? input('verifyPath').value : null) {
  certificatePath = path;
  certificateArchive = archive;
  input('certPassword').value = '';
  text('certText', '');
  const dialog = el<HTMLDialogElement>('pclzCertificateDialog');
  if (!dialog.open) dialog.showModal();
  updateButtons();
}
el<HTMLButtonElement>('certClose').onclick = () => el<HTMLDialogElement>('pclzCertificateDialog').close();
el<HTMLButtonElement>('browseCert').onclick = async () => {
  const path = await open({ multiple: false, filters: [{ name: 'Collection certificate (.2rt.pclz)', extensions: ['pclz'] }] });
  if (typeof path === 'string') openCertificate(path);
};
el<HTMLButtonElement>('certRead').onclick = async () => {
  if (!certificatePath) return;
  const password = input('certPassword').value || null;
  input('certPassword').value = '';
  const host = el('certText');
  host.textContent = 'Reading certificate…';
  try {
    const spans = await invoke<CertificateSpan[]>('pclz_cert_view', { path: certificatePath, password });
    const fragment = document.createDocumentFragment();
    for (const token of spans) {
      const span = document.createElement('span');
      span.className = token.class ? `cert-${token.class}` : '';
      span.textContent = token.text;
      fragment.append(span);
    }
    host.replaceChildren(fragment);
  } catch (error) { host.textContent = String(error); }
};
el<HTMLButtonElement>('certCompare').onclick = async () => {
  if (!certificatePath || !certificateArchive) return;
  const password = input('certPassword').value || null;
  input('certPassword').value = '';
  text('certText', 'Comparing archive hash and certificate records…');
  try {
    await invoke('pclz_cert_verify', { path: certificateArchive, certificate: certificatePath, password });
    text('certText', 'Certificate matches the selected collection archive.');
  } catch (error) { text('certText', String(error)); }
};
for (const [id, plain] of [['certPlain', true], ['certBinary', false]] as const) {
  el<HTMLButtonElement>(id).onclick = async () => {
    const path = certificatePath;
    if (!path) return;
    const selected = await save({
      defaultPath: path.replace(/\.2rt\.pclz$/i, '') + (plain ? '.plain.2rt.pclz' : '.encoded.2rt.pclz'),
      filters: [{ name: 'Collection certificate', extensions: ['pclz'] }]
    });
    if (!selected) return;
    const output = /\.2rt\.pclz$/i.test(selected) ? selected : selected.replace(/\.pclz$/i, '') + '.2rt.pclz';
    const password = input('certPassword').value || null;
    input('certPassword').value = '';
    try {
      await invoke('pclz_cert_convert', { path, output, plain, password });
      text('certText', `Certificate copy saved to ${output}`);
    } catch (error) { text('certText', String(error)); }
  };
}
el<HTMLSelectElement>('certStorage').onchange = () => {
  input('exportCertPassword').hidden = el<HTMLSelectElement>('certStorage').value !== '2';
  input('exportCertPassword').value = '';
};
el<HTMLButtonElement>('saveCert').onclick = async () => {
  if (!collectionInfo.verify) return;
  const storage = Number(el<HTMLSelectElement>('certStorage').value);
  const password = storage === 2 ? input('exportCertPassword').value : null;
  if (storage === 2 && !password) { input('exportCertPassword').focus(); return; }
  const path = input('verifyPath').value;
  const selected = await save({ defaultPath: path.replace(/\.pclz$/i, '.2rt.pclz'), filters: [{ name: 'Collection certificate', extensions: ['pclz'] }] });
  if (!selected) return;
  const output = /\.2rt\.pclz$/i.test(selected) ? selected : selected.replace(/\.pclz$/i, '') + '.2rt.pclz';
  input('exportCertPassword').value = '';
  void run('pclz_cert_write', { path, output, storage, password }, () => {
    setStatus('Verified collection certificate exported');
    showResult(output);
  });
};

async function loadArchive(path: string, target: 'extract' | 'verify') {
  if (/\.2rt\.pclz$/i.test(path)) { openCertificate(path); return; }
  collectionInfo[target] = null;
  if (target === 'verify') {
    el('saveCert').hidden = true;
    el('certStorage').hidden = true;
    input('exportCertPassword').hidden = true;
    input('exportCertPassword').value = '';
  }
  if (/\.pclz$/i.test(path)) {
    const pathInput = input(target === 'extract' ? 'extractPath' : 'verifyPath');
    pathInput.value = path;
    if (target === 'extract') {
      extractInfo = null; extractChd = null; extractPs3 = null; extractPs1z = null;
      input('extractDir').value = parent(path);
    } else {
      verifyInfo = null; verifyChd = null; verifyPs3 = null; verifyPs1z = null;
    }
    const host = el(target === 'extract' ? 'extractSummary' : 'verifySummary');
    host.textContent = 'Reading collection index…';
    void showArtwork(target === 'extract' ? 'extractArtwork' : 'verifyArtwork', null);
    setGame(target, null);
    updateButtons();
    try {
      const info = await invoke<CollectionInfo>('pclz_inspect', { path });
      if (pathInput.value !== path) return;
      renderCollectionArchive(info, target);
      collectionInfo[target] = info;
      if (target === 'verify') {
        el('saveCert').hidden = false;
        el('certStorage').hidden = false;
        el<HTMLSelectElement>('certStorage').value = '1';
      }
    } catch (error) { if (pathInput.value === path) host.textContent = String(error); }
    updateButtons();
    return;
  }
  void showArtwork(target === 'extract' ? 'extractArtwork' : 'verifyArtwork', null);
  setGame(target, null);
  if (target === 'extract') extractPs1z = null; else verifyPs1z = null;
  if (/\.ps1z$/i.test(path)) {
    const summary = el<HTMLElement>(target === 'extract' ? 'extractSummary' : 'verifySummary');
    if (target === 'extract') {
      extractInfo = null; extractChd = null; extractPs3 = null;
      input('extractDir').value = parent(path);
    } else {
      verifyInfo = null; verifyChd = null; verifyPs3 = null;
    }
    const pathInput = input(target === 'extract' ? 'extractPath' : 'verifyPath');
    pathInput.value = path;
    summary.textContent = 'Inspecting PS1Z…';
    updateButtons();
    try {
      const manifest = await invoke<Ps1zManifest>('inspect_ps1z', { path });
      if (pathInput.value !== path) return;
      if (target === 'extract') extractPs1z = manifest; else verifyPs1z = manifest;
      summary.innerHTML = properties([
        ['Collection', manifest.metadata.title], ['Discs', String(manifest.discs.length)],
        ['Certificate', signatureText(manifest)]
      ]);
      const serial = manifest.discs[0]?.serial;
      if (serial) void showArtwork(target === 'extract' ? 'extractArtwork' : 'verifyArtwork', { platform: 'ps1', serial });
      if (target === 'extract') {
        const label = document.createElement('label');
        label.textContent = 'Discs to restore ';
        const select = document.createElement('select');
        select.id = 'ps1zDiscNumber';
        select.add(new Option('All discs', ''));
        for (const disc of manifest.discs) select.add(new Option(`Disc ${disc.number} — ${disc.files[0].path}`, String(disc.number)));
        label.append(select);
        summary.append(label);
      }
    } catch (error) {
      if (pathInput.value === path) summary.textContent = String(error);
    }
    updateButtons();
    return;
  }
  if (/\.ps[23]z$/i.test(path)) {
    const summary = el<HTMLElement>(target === 'extract' ? 'extractSummary' : 'verifySummary');
    input(target === 'extract' ? 'extractPath' : 'verifyPath').value = path;
    if (target === 'extract') { extractInfo = null; extractChd = null; extractPs3 = null; input('extractDir').value = parent(path); }
    else { verifyInfo = null; verifyChd = null; verifyPs3 = null; }
    summary.textContent = 'Inspecting ISO archive…'; updateButtons();
    try { const info = await invoke<Ps3Info>('inspect_ps3z', { path });
      if (target === 'extract') extractPs3 = info; else verifyPs3 = info;
      summary.innerHTML = properties([['Platform:', info.platform], ['Disc type:', info.media], ['Restored file:', info.original_name], ['Original size:', size(info.original_size)], ['Archive size:', size(info.archive_size || 0)], ['Original SHA-256:', known(info.sha256)], ['Verification:', 'Run Verify to decode and hash every byte']]);
      setGame(target, settings.detect ? { title: titleFor(info.title_id), platform: info.platform, serial: info.title_id, region: regionFor(info.title_id), format: `${info.format} (ISO)`, bytes: info.original_size, artworkId: info.title_id } : { format: info.format, bytes: info.original_size });
    } catch (error) { summary.textContent = String(error); } updateButtons(); return;
  }
  if (!/\.chd$/i.test(path)) { await loadPx1(path, target); return; }
  const summary = el<HTMLElement>(target === 'extract' ? 'extractSummary' : 'verifySummary');
  input(target === 'extract' ? 'extractPath' : 'verifyPath').value = path;
  if (target === 'extract') { extractInfo = null; extractChd = null; extractPs3 = null; input('extractDir').value = parent(path); }
  else { verifyInfo = null; verifyChd = null; verifyPs3 = null; }
  summary.textContent = 'Inspecting CHD…'; updateButtons();
  try {
    const disc = await invoke<Ps2Source>('inspect_ps2', { path, binPath: null });
    if (target === 'extract') extractChd = disc; else verifyChd = disc;
    const originalKnown = !disc.confidence.includes('no original-hash');
    summary.innerHTML = properties([
      ['Platform:', disc.platform], ['Disc type:', disc.media], ['Original format:', originalKnown ? (disc.files.length > 1 ? 'BIN/CUE' : 'ISO') : 'Unknown'],
      ['Original size:', originalKnown ? size(disc.original_size) : 'Unknown'], ['CHD size:', size(disc.compressed_size ?? disc.original_size)],
      ['Verification:', disc.confidence.includes('no original-hash') ? 'Original hashes unavailable' : 'Run Verify to check CHD integrity']
    ]);
    void showArtwork(target === 'extract' ? 'extractArtwork' : 'verifyArtwork', disc.serial && disc.platform === 'PlayStation 2' ? { platform: 'ps2', serial: disc.serial } : null);
    setGame(target, settings.detect ? { title: disc.title || titleFor(disc.serial), platform: disc.platform, serial: disc.serial, region: regionFor(disc.serial), format: `CHD (${disc.media})`, bytes: originalKnown ? disc.original_size : undefined, artworkId: disc.serial } : { format: 'CHD', bytes: originalKnown ? disc.original_size : undefined });
  } catch (error) { summary.textContent = String(error); }
  updateButtons();
}
el<HTMLButtonElement>('browseExtract').onclick = async () => { const path = await open({ multiple: false, filters: [{ name: 'Disc archive', extensions: ['px1', 'chd', 'ps1z', 'ps2z', 'ps3z', 'pclz'] }] }); if (typeof path === 'string') await loadArchive(path, 'extract'); };
el<HTMLButtonElement>('browseVerify').onclick = async () => { const path = await open({ multiple: false, filters: [{ name: 'Disc archive', extensions: ['px1', 'chd', 'ps1z', 'ps2z', 'ps3z', 'pclz'] }] }); if (typeof path === 'string') await loadArchive(path, 'verify'); };
el<HTMLButtonElement>('browseDir').onclick = async () => { const path = await open({ directory: true, multiple: false }); if (typeof path === 'string') { input('extractDir').value = path; updateButtons(); } };
function renderPs2Summary(disc: Ps2Source, result?: {
  format: string; original: number; compressed: number; verification: string;
}) {
  const original = result?.original ?? disc.original_size;
  const compressed = result?.compressed ?? disc.compressed_size;
  const canCompare = compressed != null && original > 0 && !disc.confidence.includes('no original-hash');
  const change = canCompare
    ? compressed < original ? `Saved ${size(original - compressed)}`
      : compressed > original ? `Larger by ${size(compressed - original)}` : 'No change'
    : 'Pending compression';
  const formats = disc.format === 'ISO' && disc.platform === 'PlayStation 2' ? 'CHD or PS2Z' : 'CHD';
  el<HTMLElement>('ps2Summary').innerHTML = properties([
    ['Platform:', disc.platform], ['Disc type:', disc.media], ['Original format:', disc.format],
    ['Title:', known(disc.title)], ['Serial:', known(disc.serial)], ['Volume:', known(disc.volume_id)],
    ['Original size:', size(original)], ['Output options:', formats],
    ['Output format:', result?.format ?? (disc.format === 'CHD' ? 'CHD' : ps2Format.value.toUpperCase())],
    ['Compressed size:', compressed == null ? 'Pending compression' : size(compressed)],
    ['Ratio:', canCompare ? `${(compressed / original * 100).toFixed(1)}%` : disc.format === 'CHD' ? 'Original size unavailable' : 'Pending compression'],
    ['Storage change:', !canCompare && disc.format === 'CHD' ? 'Original size unavailable' : change],
    ['Verification:', result?.verification ?? (disc.format === 'CHD' ? 'Run Verify CHD' : 'Pending compression')],
    ['Detection:', disc.confidence]
  ]) + (disc.platform === 'PlayStation' && disc.format === 'ISO' ? '<p class="note">PS1 ISO is not supported; select its BIN/CUE dump.</p>' : '');
}

async function loadPs2(path: string, binPath: string | null = null) {
  const loadId = ++ps2LoadId;
  activeSource = 'ps2'; source = null; setMode('compress');
  setGame('compress', null);
  void showArtwork('ps2Artwork', null);
  ps2Source = null; ps2BinPath = binPath; input('ps2Path').value = path; input('ps2Bin').value = binPath || '';
  text('ps2Summary', 'Inspecting disc…');
  try {
    const disc = await invoke<Ps2Source>('inspect_ps2', { path, binPath });
    if (loadId !== ps2LoadId) return;
    ps2Source = disc;
    if (disc.format === 'BIN/CUE') input('ps2Bin').value = disc.files[0];
    el<HTMLSelectElement>('ps2Format').value = disc.format === 'ISO' && disc.platform === 'PlayStation 2' ? 'ps2z' : 'chd';
    input('ps2Output').value = path.replace(/\.[^.\\/]+$/, '') + '.' + el<HTMLSelectElement>('ps2Format').value;
    renderPs2Summary(disc);
    void showArtwork('ps2Artwork', disc.serial && disc.platform === 'PlayStation 2' ? { platform: 'ps2', serial: disc.serial } : null);
    setGame('compress', settings.detect ? { title: disc.title || titleFor(disc.serial), platform: disc.platform, serial: disc.serial, region: regionFor(disc.serial), disc: discFor(disc.serial), format: `${disc.format} · ${disc.media}`, bytes: disc.original_size, artworkId: disc.serial } : { format: disc.format, bytes: disc.original_size });
    updateButtons();
  } catch (e) { if (loadId === ps2LoadId) text('ps2Summary', String(e)); }
  updateButtons();
}
el<HTMLButtonElement>('browsePs2').onclick = async () => { const p = await open({ multiple: false, filters: [{ name: 'Disc image', extensions: ['iso', 'cue', 'chd'] }] }); if (typeof p === 'string') await loadDisc(p); };
el<HTMLSelectElement>('ps2Platform').onchange = async () => {
  if (input('ps2Platform').value === 'PlayStation' && ps2Source?.format === 'BIN/CUE') { await loadCue(ps2Source.path, ps2BinPath); return; }
  if (input('ps2Platform').value === 'PlayStation 3' && ps2Source) {
    try { await invoke<Ps3Info>('inspect_ps3', { path: ps2Source.path }); await loadPs3(ps2Source.path); }
    catch (error) { input('ps2Platform').value = 'auto'; text('ps2Summary', `PS3 identification failed: ${error}`); }
  }
};
el<HTMLButtonElement>('browsePs2Bin').onclick = async () => { const p = await open({ multiple: false, filters: [{ name: 'BIN image', extensions: ['bin'] }] }); if (typeof p === 'string' && input('ps2Path').value) await loadPs2(input('ps2Path').value, p); };
const ps2Format = el<HTMLSelectElement>('ps2Format');
ps2Format.onchange = () => {
  input('ps2Output').value = input('ps2Output').value.replace(/\.(ps2z|chd)$/i, '') + '.' + ps2Format.value;
  if (ps2Source) renderPs2Summary(ps2Source);
};
input('ps2Output').oninput = updateButtons;
el<HTMLButtonElement>('browsePs2Output').onclick = async () => {
  const extension = ps2Format.value;
  const path = await save({
    defaultPath: input('ps2Output').value || undefined,
    filters: [{ name: extension.toUpperCase() + ' archive', extensions: [extension] }]
  });
  if (path) { input('ps2Output').value = path; updateButtons(); }
};
el<HTMLButtonElement>('doPs2Compress').onclick = () => {
  const path = input('ps2Output').value.trim();
  if (!ps2Source || !path) return;
  const disc = ps2Source;
  renderPs2Summary(disc);
  const extension = ps2Format.value;
  const outputPath = path.replace(/\.(ps2z|chd)$/i, '') + '.' + extension;
  input('ps2Output').value = outputPath;
  if (extension === 'ps2z') {
    void run<Ps3Report>('compress_ps2z', { path: ps2Source.path, outputPath }, ({ info }) => {
      setStatus('PS2Z created and verified');
      if (ps2Source === disc && info.archive_size != null) renderPs2Summary(disc, {
        format: 'PS2Z', original: info.original_size, compressed: info.archive_size,
        verification: 'SHA-256 verified'
      });
      showResult(`PS2Z: ${size(info.archive_size ?? 0)} / Original: ${size(info.original_size)} | SHA-256 passed`);
      lastOutput = outputPath;
      el<HTMLElement>('resultActions').hidden = false;
      el<HTMLButtonElement>('verifyResult').hidden = false;
      text('verifyResult', 'Verify PS2Z');
    });
    return;
  }
  const source = { ...ps2Source, platform: input('ps2Platform').value === 'auto' ? ps2Source.platform : 'PlayStation 2' };
  void run<ChdReport>('compress_ps2', { source, outputPath }, report => {
    const original = report.manifest.files.reduce((sum, f) => sum + f.size, 0);
    if (ps2Source === disc) renderPs2Summary(disc, {
      format: 'CHD', original, compressed: report.manifest.chd_size,
      verification: report.verified ? 'Exact restoration verified' : report.warning ?? 'Original bytes could not be verified'
    });
    showResult(`CHD: ${size(report.manifest.chd_size)} / Original: ${size(original)}   Ratio: ${(report.manifest.chd_size / original * 100).toFixed(1)}%   ${report.warning || 'Exact restoration verified'}`);
    lastOutput = outputPath;
    el<HTMLElement>('resultActions').hidden = false;
    el<HTMLButtonElement>('verifyResult').hidden = false;
    text('verifyResult', 'Verify CHD');
  });
};
el<HTMLButtonElement>('doPs2Batch').onclick = async () => {
  const paths = await open({ multiple: true, filters: [{ name: 'PS2 ISO or CUE', extensions: ['iso', 'cue'] }] });
  if (!Array.isArray(paths) || paths.length === 0) return;
  const outputDir = await open({ directory: true, multiple: false }); if (typeof outputDir !== 'string') return;
  busy = true; updateButtons();
  for (const p of paths) {
    try {
      const source = await invoke<Ps2Source>('inspect_ps2', { path: p, binPath: null });
      if (source.platform !== 'PlayStation 2') { log(`Skipped unidentified disc: ${base(p)}`); continue; }
      const outputPath = outputDir.replace(/[\\/]$/, '') + '\\' + base(p).replace(/\.[^.]+$/, '.chd');
      const report = await invoke<ChdReport>('compress_ps2', { source, outputPath });
      log(`${base(p)}: ${size(report.manifest.chd_size)}; ${report.warning || 'exact'}`);
    } catch (e) { log(`${base(p)}: ${e}`); }
  }
  busy = false; updateButtons(); showResult('Batch finished. See Log for each disc and any warnings.');
};
async function loadPs3(path: string, linkedCue: string | null = null) {
  const loadId = ++ps3LoadId;
  activeSource = 'ps3'; ps3Source = null; setMode('compress'); input('ps3Path').value = path;
  setGame('compress', null);
  input('ps3ArtId').value = '';
  void showArtwork('ps3Artwork', null);
  text('ps3Summary', 'Inspecting PS3 ISO…'); updateButtons();
  try { const info = await invoke<Ps3Info>('inspect_ps3', { path }); if (loadId !== ps3LoadId) return; ps3Source = info;
    input('ps3Output').value = path.replace(/\.iso$/i, '.ps3z');
    el<HTMLElement>('ps3Summary').innerHTML = properties([['Platform:', info.platform], ['Title ID:', known(info.title_id)], ['Disc type:', info.media], ['Original format:', info.format], ['Original size:', size(info.original_size)], ['Compression format:', 'PS3Z (zstd)'], ['Detection:', info.confidence]]) + (linkedCue ? '<p class="note">Opened the ISO referenced by the CUE. PS3Z preserves the ISO; keep the original CUE separately.</p>' : '');
    input('ps3ArtId').value = info.title_id || '';
    void showArtwork('ps3Artwork', info.title_id ? { platform: 'ps3', serial: info.title_id } : null, settings.download && settings.cache);
    setGame('compress', settings.detect ? { title: info.title || titleFor(info.title_id), platform: info.platform, serial: info.title_id, region: regionFor(info.title_id), format: `${info.format} · ${info.media}`, bytes: info.original_size, artworkId: info.title_id } : { format: info.format, bytes: info.original_size });
  } catch (error) { if (loadId === ps3LoadId) text('ps3Summary', String(error)); } updateButtons();
}
el<HTMLButtonElement>('browsePs3').onclick = async () => { const p = await open({ multiple: false, filters: [{ name: 'PS3 ISO', extensions: ['iso'] }] }); if (typeof p === 'string') await loadDisc(p); };
input('ps3ArtId').onchange = () => { const id = input('ps3ArtId').value.trim().toUpperCase();
  void showArtwork('ps3Artwork', /^[A-Z]{4}[0-9]{5}$/.test(id) ? { platform: 'ps3', serial: id } : null, settings.download && settings.cache);
  if (gameStates.compress?.platform === 'PlayStation 3') setGame('compress', { ...gameStates.compress, artworkId: id });
};
el<HTMLButtonElement>('browsePs3Output').onclick = async () => { const p = await save({ defaultPath: input('ps3Output').value || undefined, filters: [{ name: 'PS3Z archive', extensions: ['ps3z'] }] }); if (p) { input('ps3Output').value = p; updateButtons(); } };
el<HTMLButtonElement>('doPs3Compress').onclick = () => { if (!ps3Source) return;
  void run<Ps3Report>('compress_ps3', { path: ps3Source.path, outputPath: input('ps3Output').value }, report => {
    const a = report.info.archive_size || 0, b = report.info.original_size;
    setStatus('PS3 ISO archived; exact restoration verified');
    showResult(`Original: ${size(b)}   PS3Z: ${size(a)}   Ratio: ${(a / b * 100).toFixed(1)}%   Original ISO SHA-256: PASS`);
    lastOutput = input('ps3Output').value; el<HTMLElement>('resultActions').hidden = false; el<HTMLButtonElement>('verifyResult').hidden = false; text('verifyResult', 'Verify PS3Z');
  });
};
input('pxOutput').oninput = updateButtons;

el<HTMLButtonElement>('doCompress').onclick = () => {
  if (!source) return;
  const output = input('pxOutput').value;
  const number = Number(input('discNumber').value || source.disc.disc_number);
  const bestSize = input('level').value === 'best';
  const combined = input('level').value === 'combined';
  lastOutput = output;
  void run<Report>('compress_disc', { cuePath: source.cue_path, binPath: manualBinPath, outputPath: output, level: bestSize || combined ? 19 : Number(input('level').value), bestSize, combined, title: input('title').value || source.disc.title || null, discNumber: Number.isInteger(number) && number > 0 ? number : null }, report => {
    const original = report.manifest.bin.size + report.manifest.cue.size;
    const saved = original - report.px1_size;
    const change = saved >= 0 ? `Saved: ${size(saved)}` : `Larger: ${size(-saved)}`;
    setStatus('Compression complete; verification passed');
    showResult(`Original: ${size(original)}   PX1: ${size(report.px1_size)}   ${change}   Ratio: ${(report.px1_size / original * 100).toFixed(1)}%   BIN/CUE SHA-256: PASS`);
    el<HTMLElement>('resultActions').hidden = false;
    el<HTMLButtonElement>('verifyResult').hidden = false;
    text('verifyResult', 'Verify PX1');
  });
};
el<HTMLButtonElement>('doExtract').onclick = () => {
  if (collectionInfo.extract) { processCollection('extract'); return; }
  if (extractPs1z) {
    const discNumber = Number(el<HTMLSelectElement>('ps1zDiscNumber').value) || null;
    void run<string>('extract_ps1z', { path: input('extractPath').value, outputDir: input('extractDir').value, discNumber }, folder => {
      lastOutput = folder;
      setStatus('Restored PS1 disc files match the certificate');
      showResult(folder);
      el<HTMLElement>('resultActions').hidden = false;
      el<HTMLButtonElement>('verifyResult').hidden = true;
    });
    return;
  }
  if (extractPs3) {
    void run<Ps3Report>('extract_ps3', { path: input('extractPath').value, outputDir: input('extractDir').value }, report => {
      setStatus('Restored ISO matches stored SHA-256'); showResult(`Restored ${report.info.original_name} byte for byte. SHA-256: PASS`);
      lastOutput = input('extractDir').value; el<HTMLElement>('resultActions').hidden = false; el<HTMLButtonElement>('verifyResult').hidden = true;
    }); return;
  }
  if (extractChd) {
    void run<ChdReport>('extract_ps2', { path: input('extractPath').value, outputDir: input('extractDir').value }, report => {
      setStatus(report.verified ? 'Restoration matched original hashes' : 'Restoration completed with warning');
      showResult(report.verified ? 'Restored files match original SHA-256 hashes byte for byte.' : report.warning || 'Original bytes could not be proven.');
      lastOutput = input('extractDir').value; el<HTMLElement>('resultActions').hidden = false; el<HTMLButtonElement>('verifyResult').hidden = true;
    });
    return;
  }
  if (!extractInfo) return;
  void run<Report>('extract_disc', { path: input('extractPath').value, outputDir: input('extractDir').value }, report => {
    lastOutput = input('extractDir').value.replace(/[\\/]$/, '') + '\\' + report.manifest.bin.name;
    setStatus('Extraction complete; BIN and CUE verified');
    showResult(`BIN: VERIFIED   CUE: VERIFIED   Chunks: ${report.chunks_verified}`);
    el<HTMLElement>('resultActions').hidden = false;
    el<HTMLButtonElement>('verifyResult').hidden = true;
  });
};
el<HTMLButtonElement>('doVerify').onclick = () => {
  if (collectionInfo.verify) { processCollection('verify'); return; }
  if (verifyPs1z) {
    void run<Ps1zManifest>('verify_ps1z', { path: input('verifyPath').value }, manifest => {
      setStatus('PS1Z verified');
      showResult(`All ${manifest.discs.length} discs match the .2rt certificate. ${signatureText(manifest)}`);
    });
    return;
  }
  if (verifyPs3) {
    void run<Ps3Report>('verify_ps3', { path: input('verifyPath').value }, report => {
      setStatus(`${report.info.format} verified`); showResult(`Decoded ISO size and SHA-256 match: ${report.info.original_name}`);
    }); return;
  }
  if (verifyChd) {
    void run<ChdReport>('verify_ps2', { path: input('verifyPath').value }, report => {
      setStatus('CHD integrity verified'); showResult(report.warning || 'CHD integrity verified; original bytes matched at creation.');
    });
    return;
  }
  if (!verifyInfo) return;
  void run<Report>('verify_disc', { path: input('verifyPath').value }, report => {
    setStatus('Verification passed');
    const result = el<HTMLElement>('result');
    result.hidden = false;
    result.classList.remove('error');
    result.innerHTML = properties([
      ['Header:', 'PASS'], ['Manifest:', 'PASS'], ['Chunks:', `${report.chunks_verified} / ${report.manifest.chunk_count}`],
      ['BIN SHA-256:', 'PASS'], ['CUE SHA-256:', 'PASS'], ['Container:', 'PASS'], ['Overall:', 'PASS']
    ]);
  });
};
el<HTMLButtonElement>('cancel').onclick = () => { void invoke('cancel_job'); setStatus('Cancelling…'); log('Cancellation requested'); };
el<HTMLButtonElement>('openFolder').onclick = () => { void revealItemInDir(lastOutput); };
el<HTMLButtonElement>('verifyResult').onclick = () => { setMode('verify'); void loadArchive(lastOutput, 'verify'); };
el<HTMLButtonElement>('toggleLog').onclick = () => {
  const pane = el<HTMLElement>('logPane');
  pane.hidden = !pane.hidden;
  text('toggleLog', pane.hidden ? 'Show Log' : 'Hide Log');
  el<HTMLButtonElement>('toggleLog').setAttribute('aria-expanded', String(!pane.hidden));
};
el<HTMLButtonElement>('copyLog').onclick = () => { void navigator.clipboard.writeText(el<HTMLPreElement>('log').textContent || ''); };
el<HTMLButtonElement>('saveLog').onclick = async () => { const path = await save({ defaultPath: 'px1-log.txt', filters: [{ name: 'Text', extensions: ['txt'] }] }); if (path) { try { await invoke('save_log', { path, content: el<HTMLPreElement>('log').textContent || '' }); log(`Saved log to ${path}`); } catch (error) { log(`Could not save log: ${error}`); } } };
el<HTMLButtonElement>('clearLog').onclick = () => { text('log', ''); };

void listen<Progress>('px1-progress', event => {
  const progress = event.payload;
  const stage = progress.stage.split(' — ').at(-1) ?? progress.stage;
  const byteStage = ['Hashing source', 'Sealing container', 'Checking container', 'Compressing collection file', 'Checking collection file'].includes(stage);
  text('activityTitle', progress.stage);
  setStatus(progress.total ? byteStage ? `${progress.stage}: ${size(progress.done)} / ${size(progress.total)}` : `${progress.stage} chunk ${progress.done} / ${progress.total}` : progress.stage);
  el<HTMLProgressElement>('progress').value = progress.total ? Math.round(progress.done / progress.total * 100) : 0;
  if (progress.stage === 'Compressing' && source) {
    const read = Math.min(source.bin_size, progress.done * 4 * 1024 * 1024);
    const speed = progress.elapsed_seconds ? read / progress.elapsed_seconds : 0;
    const remaining = progress.done && progress.elapsed_seconds ? Math.ceil((progress.total - progress.done) * progress.elapsed_seconds / progress.done) : 0;
    text('jobNumbers', `${size(read)} / ${size(source.bin_size)}     ${size(speed)}/s     ~${remaining}s remaining     Written ${size(progress.bytes_written)}`);
  } else if (byteStage) {
    const speed = progress.elapsed_seconds ? progress.done / progress.elapsed_seconds : 0;
    text('jobNumbers', `${size(progress.done)} / ${size(progress.total)}${speed ? `     ${size(speed)}/s` : ''}`);
  }
  else text('jobNumbers', progress.total ? `${progress.done} / ${progress.total} chunks` : '');
});
void getCurrentWebview().onDragDropEvent(event => {
  if (event.payload.type !== 'drop' || busy) return;
  const path = event.payload.paths[0];
  if (!path) return;
  if (mode === 'collection' && /\.pclz$/i.test(path)) {
    if (/\.2rt\.pclz$/i.test(path)) openCertificate(path, displayedCollection?.path ?? null);
    else void viewCollection(path);
  } else if (/\.(cue|iso)$/i.test(path)) { setMode('compress'); void loadDisc(path); }
  else if (/\.(px1|chd|ps[123]z|pclz)$/i.test(path)) { const target = mode === 'verify' ? 'verify' : 'extract'; setMode(target); void loadArchive(path, target); }
});
log('Ready. Select a CUE, ISO, or disc archive.');
