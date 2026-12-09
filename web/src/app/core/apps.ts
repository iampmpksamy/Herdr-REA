/**
 * Where every OpTermix app is downloaded from (0.11.0): the files of one release on GitHub. The
 * names are the packagers' own; protocol/rea-protocol/fixtures/downloads/files.json pins them for
 * the web app, the Android app and the desktop app alike.
 */
export const RELEASES = 'https://github.com/iampmpksamy/OpTermix/releases';

export type DownloadFile = 'windows_msi' | 'windows_zip' | 'linux_deb' | 'linux_tar' | 'android_apk';

const NAMES: Record<DownloadFile, (v: string) => string> = {
  windows_msi: (v) => `OpTermix-${v}-x64.msi`,
  windows_zip: (v) => `OpTermix-${v}-x64.zip`,
  linux_deb: (v) => `optermix_${v}_amd64.deb`,
  linux_tar: (v) => `OpTermix-${v}-linux-x86_64.tar.gz`,
  android_apk: (v) => `OpTermix-${v}.apk`,
};

/** The release page that always shows the newest release. */
export const LATEST = `${RELEASES}/latest`;

/**
 * The address of one file of release `version`, or the newest release's page when `version` is
 * not a plain x.y.z (nothing else is ever put into an address).
 */
export function downloadUrl(file: DownloadFile, version: string | null | undefined): string {
  const v = version ?? '';
  return /^\d{1,4}\.\d{1,4}\.\d{1,4}$/.test(v) ? `${RELEASES}/download/v${v}/${NAMES[file](v)}` : LATEST;
}
