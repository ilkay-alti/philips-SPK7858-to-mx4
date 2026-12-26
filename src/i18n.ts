import type { Language } from "./types/config";

export interface Translations {
  appSubtitleProfile: string;
  engineActive: string;
  enginePaused: string;
  engineInactive: string;
  btnPause: string;
  btnResume: string;
  btnPreviewRing: string;
  btnHideRing: string;
  btnReload: string;
  btnReloading: string;
  tabProfiles: string;
  tabRing: string;
  tabHaptics: string;
  tabSystem: string;
  noticeInputEngine: string;
  msgReloaded: string;
  msgReloadedFromDisk: string;
  msgSavedLive: string;
  processMatchLabel: string;
  hwheelTitle: string;
  hwheelInvert: string;
  hwheelLeft: string;
  hwheelRight: string;
  hwheelThreshold: string;
  hwheelMultiplier: string;
  sideBackTitle: string;
  sideForwardTitle: string;
  middleButtonTitle: string;
  holdTimeoutOverrideLabel: string;
  middleButtonHint: string;
  tapAction: string;
  tapActionOptional: string;
  holdAction: string;
  gestureUp: string;
  gestureDown: string;
  gestureLeft: string;
  gestureRight: string;
  shiftWheelUp: string;
  shiftWheelDown: string;
  shiftHWheelLeft: string;
  shiftHWheelRight: string;
  shiftMiddleClick: string;
  shiftLayerHint: string;
  inheritHint: string;
  ringHoverHint: (deadzonePx: number) => string;
  ringSlicesTitle: (count: number) => string;
  addSlice: string;
  removeSliceTitle: string;
  labelPlaceholder: string;
  ringCancel: string;
  ringHoldCaption: string;
  hapticsSectionTitle: string;
  hapticsEnabled: string;
  hapticsThemeLabel: string;
  themeTaptic: string;
  themeMechanical: string;
  themeDigital: string;
  btnTestSound: string;
  hapticsVolumeLabel: (pct: number) => string;
  hapticsVerticalTicks: string;
  hapticsHorizontalTicks: string;
  hapticsRingGestureCues: string;
  hapticsVisualOsd: string;
  hapticsIdleNote: string;
  smartShiftSectionTitle: string;
  smartShiftEnabled: string;
  smartShiftVelocityLabel: (hz: number) => string;
  smartShiftMaxMultLabel: (x: number) => string;
  smartShiftInertia: string;
  smartShiftHint: string;
  deviceFilterLabel: string;
  gestureThresholdLabel: (px: number) => string;
  holdTimeoutLabel: (ms: number) => string;
  ringDeadzoneLabel: (px: number) => string;
  environmentLabel: string;
  trayCursorLabel: string;
  trayActive: string;
  trayUnavailable: string;
  cursorGlobal: string;
  cursorCenteredWayland: string;
  configPathLabel: string;
  autostartLabel: string;
  autostartHint: string;
  autostartEnabledMsg: string;
  autostartDisabledMsg: string;
  gnomeExtTitle: string;
  gnomeExtHint: string;
  gnomeExtActive: string;
  gnomeExtRelogin: string;
  gnomeExtNotInstalled: string;
  gnomeExtInstallBtn: string;
  gnomeExtInstalledMsg: string;
  languageLabel: string;
  languageHint: string;
  unsavedChanges: string;
  btnDiscard: string;
  btnSaveApply: string;
  btnSaving: string;
  newSlicePrefix: string;
}

export const TRANSLATIONS: Record<Language, Translations> = {
  en: {
    appSubtitleProfile: "Profile",
    engineActive: "Engine Active",
    enginePaused: "Paused",
    engineInactive: "Engine Inactive",
    btnPause: "Pause",
    btnResume: "Resume",
    btnPreviewRing: "Preview Ring",
    btnHideRing: "Hide Ring",
    btnReload: "Reload",
    btnReloading: "Reloading...",
    tabProfiles: "Profiles & Remapping",
    tabRing: "Actions Ring (4–8)",
    tabHaptics: "Haptics & SmartShift",
    tabSystem: "Device & System",
    noticeInputEngine: "Input Engine Notice",
    msgReloaded: "config.json reloaded.",
    msgReloadedFromDisk: "Reloaded from disk.",
    msgSavedLive: "Saved and applied live.",
    processMatchLabel: "Process Match (comma-separated, `*` for fallback)",
    hwheelTitle: "Horizontal Wheel (HWHEEL)",
    hwheelInvert: "Invert Direction",
    hwheelLeft: "Scroll Left",
    hwheelRight: "Scroll Right",
    hwheelThreshold: "Threshold",
    hwheelMultiplier: "Multiplier",
    sideBackTitle: "Side Back (side_back)",
    sideForwardTitle: "Side Forward — Shift Layer (side_forward)",
    middleButtonTitle: "Middle Scroll Click (middle)",
    holdTimeoutOverrideLabel: "Hold Timeout (ms, optional)",
    middleButtonHint:
      "Single click opens Actions Ring; move to a slice and left-click to run (right-click or center click cancels). You can also switch to hold mode.",
    tapAction: "Tap Action",
    tapActionOptional: "Tap Action (optional)",
    holdAction: "Hold Action",
    gestureUp: "Gesture Up",
    gestureDown: "Gesture Down",
    gestureLeft: "Gesture Left",
    gestureRight: "Gesture Right",
    shiftWheelUp: "Shift + Wheel Up",
    shiftWheelDown: "Shift + Wheel Down",
    shiftHWheelLeft: "Shift + HWheel Left",
    shiftHWheelRight: "Shift + HWheel Right",
    shiftMiddleClick: "Shift + Middle Click",
    shiftLayerHint:
      "Hold Side Forward and scroll/click for secondary chords; quick tap runs BrowserForward.",
    inheritHint:
      "Leave blank on non-Default profiles to inherit Default button bindings automatically.",
    ringHoverHint: (px) => `Hover over slices to preview angle & deadzone (${px}px)`,
    ringSlicesTitle: (count) => `Ring Slices (${count} / 8)`,
    addSlice: "+ Add Slice",
    removeSliceTitle: "Remove slice (min 4)",
    labelPlaceholder: "Label",
    ringCancel: "Cancel",
    ringHoldCaption: "Hold...",
    hapticsSectionTitle: "Psychoacoustic Audio Haptics",
    hapticsEnabled: "Enable Haptic Audio",
    hapticsThemeLabel: "Sound Theme",
    themeTaptic: "Taptic (MagSpeed)",
    themeMechanical: "Mechanical",
    themeDigital: "Digital",
    btnTestSound: "Test Sound",
    hapticsVolumeLabel: (pct) => `Volume: ${pct}%`,
    hapticsVerticalTicks: "Vertical scroll ratchet ticks (fades in Free-Spin)",
    hapticsHorizontalTicks: "Horizontal wheel (HWHEEL) clicks",
    hapticsRingGestureCues: "Actions Ring, 2s hold & gesture confirmation cues",
    hapticsVisualOsd: "Show 450ms transparent OSD feedback pill",
    hapticsIdleNote:
      "Synthesized in Rust (<5 ms latency). Audio stream auto-closes after 2.5s of silence (0% idle CPU).",
    smartShiftSectionTitle: "Software SmartShift (Scroll Momentum)",
    smartShiftEnabled: "Enable Dynamic SmartShift",
    smartShiftVelocityLabel: (hz) => `Free-Spin Threshold: ${hz.toFixed(1)} ticks/s`,
    smartShiftMaxMultLabel: (x) => `Max Velocity Multiplier: ${x}x`,
    smartShiftInertia: "Smooth virtual Free-Spin inertia (brakes on reverse/click)",
    smartShiftHint:
      "Slow scroll stays 1:1 with tactile clicks; rapid flick accelerates and coasts smoothly.",
    deviceFilterLabel: "Device Filter (device_filter)",
    gestureThresholdLabel: (px) => `Gesture Threshold: ${px}px`,
    holdTimeoutLabel: (ms) => `Hold Timeout: ${ms}ms`,
    ringDeadzoneLabel: (px) => `Ring Deadzone: ${px}px`,
    environmentLabel: "Environment",
    trayCursorLabel: "System Tray / Global Cursor",
    trayActive: "Active",
    trayUnavailable: "Unavailable",
    cursorGlobal: "Global",
    cursorCenteredWayland: "Centered (Wayland)",
    configPathLabel: "config.json Path",
    autostartLabel: "Start automatically in background at login",
    autostartHint:
      "Launches silently into the top bar / system tray on boot (Linux XDG Autostart & Windows Startup). Left-click the tray icon to open Settings.",
    autostartEnabledMsg: "Autostart at login enabled.",
    autostartDisabledMsg: "Autostart at login disabled.",
    gnomeExtTitle: "GNOME Wayland Multi-Monitor & Profile Integration",
    gnomeExtHint:
      "Installs a tiny companion GNOME Shell extension for pixel-exact Actions Ring placement across 2–4 monitors and automatic per-app profile switching.",
    gnomeExtActive: "Active",
    gnomeExtRelogin: "Installed (re-login once to activate)",
    gnomeExtNotInstalled: "Not installed",
    gnomeExtInstallBtn: "Install & Enable Extension",
    gnomeExtInstalledMsg:
      "GNOME extension installed. Log out and back in once if GNOME Shell does not activate it immediately.",
    languageLabel: "Interface Language",
    languageHint: "Applies immediately to Settings, Actions Ring, and System Tray.",
    unsavedChanges: "Unsaved changes in config.json",
    btnDiscard: "Discard",
    btnSaveApply: "Save & Apply",
    btnSaving: "Saving...",
    newSlicePrefix: "Action",
  },
  tr: {
    appSubtitleProfile: "Profil",
    engineActive: "Motor Aktif",
    enginePaused: "Duraklatıldı",
    engineInactive: "Motor Pasif",
    btnPause: "Duraklat",
    btnResume: "Devam Ettir",
    btnPreviewRing: "Halkayı Önizle",
    btnHideRing: "Halkayı Gizle",
    btnReload: "Yeniden Yükle",
    btnReloading: "Yükleniyor...",
    tabProfiles: "Profiller & Tuş Atama",
    tabRing: "Actions Ring (4–8)",
    tabHaptics: "Haptik & SmartShift",
    tabSystem: "Cihaz & Sistem",
    noticeInputEngine: "Giriş Motoru Uyarısı",
    msgReloaded: "config.json yeniden yüklendi.",
    msgReloadedFromDisk: "Diskten yeniden yüklendi.",
    msgSavedLive: "Kaydedildi ve anlık uygulandı.",
    processMatchLabel: "Uygulama Eşleştirme (virgülle ayır, varsayılan için `*`)",
    hwheelTitle: "Yatay Tekerlek (HWHEEL)",
    hwheelInvert: "Yönü Ters Çevir",
    hwheelLeft: "Sola Kaydır",
    hwheelRight: "Sağa Kaydır",
    hwheelThreshold: "Eşik (Threshold)",
    hwheelMultiplier: "Çarpan (Multiplier)",
    sideBackTitle: "Yan Geri Tuşu (side_back)",
    sideForwardTitle: "Yan İleri — Shift Katmanı (side_forward)",
    middleButtonTitle: "Orta Tekerlek Tıkı (middle)",
    holdTimeoutOverrideLabel: "Basılı Tutma Süresi (ms, opsiyonel)",
    middleButtonHint:
      "Tek tıklama Actions Ring'i açar; dilime sürükleyip sol tıkla çalıştırabilirsin (sağ tık veya merkez iptal eder). İstersen basılı tutma moduna geçebilirsin.",
    tapAction: "Tek Tıklama (Tap)",
    tapActionOptional: "Tek Tıklama (opsiyonel)",
    holdAction: "Basılı Tutma (Hold)",
    gestureUp: "Hareket Yukarı",
    gestureDown: "Hareket Aşağı",
    gestureLeft: "Hareket Sola",
    gestureRight: "Hareket Sağa",
    shiftWheelUp: "Shift + Tekerlek Yukarı",
    shiftWheelDown: "Shift + Tekerlek Aşağı",
    shiftHWheelLeft: "Shift + Yatay Sola",
    shiftHWheelRight: "Shift + Yatay Sağa",
    shiftMiddleClick: "Shift + Orta Tık",
    shiftLayerHint:
      "Yan İleri tuşunu basılı tutup tekerleği çevirerek Zoom / medya kontrolü yapabilir, kısa tıkla BrowserForward kullanabilirsin.",
    inheritHint:
      "Default dışındaki profillerde boş bırakılan tuşlar otomatik olarak Default profilden devralınır.",
    ringHoverHint: (px) => `Dilim açısını ve ölü bölgeyi (${px}px) test etmek için üzerine gel`,
    ringSlicesTitle: (count) => `Halka Dilimleri (${count} / 8)`,
    addSlice: "+ Dilim Ekle",
    removeSliceTitle: "Dilimi kaldır (en az 4)",
    labelPlaceholder: "Etiket",
    ringCancel: "İptal",
    ringHoldCaption: "Basılı Tut...",
    hapticsSectionTitle: "Psikoakustik Haptik Ses",
    hapticsEnabled: "Haptik Sesi Etkinleştir",
    hapticsThemeLabel: "Ses Teması",
    themeTaptic: "Taptic (MagSpeed)",
    themeMechanical: "Mekanik",
    themeDigital: "Dijital",
    btnTestSound: "Sesi Test Et",
    hapticsVolumeLabel: (pct) => `Ses Seviyesi: %${pct}`,
    hapticsVerticalTicks: "Dikey tekerlek kademe tıkları (Free-Spin'de sönümlenir)",
    hapticsHorizontalTicks: "Yatay tekerlek (HWHEEL) tıkları",
    hapticsRingGestureCues: "Actions Ring, 2sn eşik ve gesture onay sesleri",
    hapticsVisualOsd: "450 ms şeffaf OSD görsel bildirimini göster",
    hapticsIdleNote:
      "Rust içinde sentezlenir (<5 ms gecikme). 2.5 sn sessizlikte ses akışı otomatik kapanır (%0 boşta CPU).",
    smartShiftSectionTitle: "Yazılımsal SmartShift (Scroll İvmesi)",
    smartShiftEnabled: "Dinamik SmartShift'i Etkinleştir",
    smartShiftVelocityLabel: (hz) => `Free-Spin Hız Eşiği: ${hz.toFixed(1)} tık/sn`,
    smartShiftMaxMultLabel: (x) => `Maksimum Hız Çarpanı: ${x}x`,
    smartShiftInertia: "Yumuşak sanal Free-Spin ataleti (ters yön/tıkta anında fren)",
    smartShiftHint:
      "Yavaş çevirmede 1:1 hassas adım + tık sesi; hızlı savurmada ivmeli kısa serbest kaydırma.",
    deviceFilterLabel: "Cihaz Filtresi (device_filter)",
    gestureThresholdLabel: (px) => `Hareket Eşiği: ${px}px`,
    holdTimeoutLabel: (ms) => `Basılı Tutma Süresi: ${ms}ms`,
    ringDeadzoneLabel: (px) => `Merkez Ölü Bölge: ${px}px`,
    environmentLabel: "Çalışma Ortamı",
    trayCursorLabel: "Sistem Tepsisi / İmleç Konumu",
    trayActive: "Aktif",
    trayUnavailable: "Kullanılamıyor",
    cursorGlobal: "Global",
    cursorCenteredWayland: "Ortalanmış (Wayland)",
    configPathLabel: "config.json Dosya Yolu",
    autostartLabel: "Sistem açılışında arka planda otomatik başlat",
    autostartHint:
      "Açılışta pencere göstermeden üst menüde / sistem tepsisinde başlar (Linux XDG Autostart & Windows Başlangıç). İkonu sol tıklayınca Ayarlar doğrudan açılır.",
    autostartEnabledMsg: "Açılışta otomatik başlatma etkinleştirildi.",
    autostartDisabledMsg: "Açılışta otomatik başlatma kapatıldı.",
    gnomeExtTitle: "GNOME Wayland Çoklu Monitör & Profil Entegrasyonu",
    gnomeExtHint:
      "2–4 monitörde sıfır kaymalı piksel hassasiyetinde Actions Ring konumlandırması ve otomatik uygulama profilleri için hafif GNOME Shell eklentisini kurar.",
    gnomeExtActive: "Aktif",
    gnomeExtRelogin: "Kuruldu (etkinleşmesi için oturumu 1 kez kapatıp açın)",
    gnomeExtNotInstalled: "Kurulu değil",
    gnomeExtInstallBtn: "Eklentiyi Kur & Etkinleştir",
    gnomeExtInstalledMsg:
      "GNOME eklentisi kuruldu. Hemen etkinleşmezse oturumu bir kez kapatıp açın.",
    languageLabel: "Arayüz Dili",
    languageHint: "Ayarlar, Actions Ring ve Sistem Tepsisine anında uygulanır.",
    unsavedChanges: "config.json içinde kaydedilmemiş değişiklikler var",
    btnDiscard: "Vazgeç",
    btnSaveApply: "Kaydet & Uygula",
    btnSaving: "Kaydediliyor...",
    newSlicePrefix: "Aksiyon",
  },
};
