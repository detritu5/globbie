import { t } from "../i18n/t";

/**
 * Nombre de apps muy usadas, por su paquete. ADB no da el nombre visible de una app, solo el del
 * paquete, y con algunos («org.thoughtcrime.securesms» es Signal) no hay quien la reconozca.
 * Las que no están aquí ni en el perfil se enseñan con su paquete.
 */
const APP_NAMES: Record<string, string> = {
  "com.whatsapp": "WhatsApp",
  "com.whatsapp.w4b": "WhatsApp Business",
  "org.telegram.messenger": "Telegram",
  "org.telegram.messenger.web": "Telegram",
  "org.thunderdog.challegram": "Telegram X",
  "org.thoughtcrime.securesms": "Signal",
  "com.facebook.orca": "Messenger",
  "com.facebook.katana": "Facebook",
  "com.instagram.android": "Instagram",
  "com.instagram.barcelona": "Threads",
  "com.twitter.android": "X (Twitter)",
  "com.zhiliaoapp.musically": "TikTok",
  "com.snapchat.android": "Snapchat",
  "com.discord": "Discord",
  "com.skype.raider": "Skype",
  "com.viber.voip": "Viber",
  "com.linkedin.android": "LinkedIn",
  "com.reddit.frontpage": "Reddit",
  "com.pinterest": "Pinterest",
  "com.Slack": "Slack",
  "com.microsoft.teams": "Microsoft Teams",
  "com.microsoft.office.outlook": "Outlook",
  "us.zoom.videomeetings": "Zoom",
  "com.google.android.gm": "Gmail",
  "com.google.android.calendar": "Google Calendar",
  "com.google.android.apps.messaging": "Google Messages",
  "com.google.android.apps.maps": "Google Maps",
  "com.google.android.apps.photos": "Google Photos",
  "com.google.android.apps.docs": "Google Drive",
  "com.google.android.apps.tasks": "Google Tasks",
  "com.google.android.apps.tachyon": "Google Meet",
  "com.google.android.apps.chromecast.app": "Google Home",
  "com.google.android.apps.walletnfcrel": "Google Wallet",
  "com.google.android.keep": "Google Keep",
  "com.google.android.contacts": "Google Contacts",
  "com.google.android.dialer": "Google Phone",
  "com.google.android.deskclock": "Google Clock",
  "com.google.android.youtube": "YouTube",
  "com.google.android.apps.youtube.music": "YouTube Music",
  "com.android.chrome": "Chrome",
  "org.mozilla.firefox": "Firefox",
  "com.spotify.music": "Spotify",
  "com.netflix.mediaclient": "Netflix",
  "com.amazon.mShop.android.shopping": "Amazon Shopping",
  "com.wallapop": "Wallapop",
  "com.waze": "Waze",
  "com.ubercab": "Uber",
  "com.paypal.android.p2pmobile": "PayPal",
  "com.revolut.revolut": "Revolut",
  "com.azure.authenticator": "Microsoft Authenticator",
  "com.google.android.apps.authenticator2": "Google Authenticator",
  "com.garmin.android.apps.connectmobile": "Garmin Connect",
  "com.strava": "Strava",
  "com.duolingo": "Duolingo",
  "ch.protonmail.android": "Proton Mail",
};

/** Apps que vienen con el móvil (Android, Vivo y Samsung): su nombre cambia con el idioma. */
const SYSTEM_NAMES: Record<string, string> = {
  "com.android.mms": "messages",
  "com.samsung.android.messaging": "messages",
  "com.android.contacts": "contacts",
  "com.samsung.android.app.contacts": "contacts",
  "com.samsung.android.dialer": "phone",
  "com.bbk.calendar": "calendar",
  "com.samsung.android.calendar": "calendar",
  "com.android.BBKClock": "clock",
  "com.sec.android.app.clockpackage": "clock",
  "com.vivo.email": "email",
  "com.samsung.android.email.provider": "email",
  "com.vivo.weather": "weather",
  "com.vivo.gallery": "gallery",
  "com.sec.android.gallery3d": "gallery",
  "com.android.camera": "camera",
  "com.sec.android.app.camera": "camera",
};

/** Nombre para enseñar: el que da Globbie, el de esta lista o, si no se conoce, el paquete. */
export function appName(pkg: string, name?: string | null): string {
  if (name && name !== pkg) return name;
  if (Object.hasOwn(SYSTEM_NAMES, pkg)) return t(`appname.${SYSTEM_NAMES[pkg]}`);
  return Object.hasOwn(APP_NAMES, pkg) ? APP_NAMES[pkg] : pkg;
}
