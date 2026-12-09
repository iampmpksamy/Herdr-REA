import { describe, expect, it } from 'vitest';
import fx from '../../../../protocol/rea-protocol/fixtures/downloads/files.json';
import { DownloadFile, LATEST, RELEASES, downloadUrl } from './apps';

describe('where the apps are downloaded from', () => {
  it('is the release files the fixtures name', () => {
    expect(RELEASES).toBe(fx.releases);
    expect(LATEST).toBe(fx.latest);
    for (const [file, url] of Object.entries(fx.files)) expect(downloadUrl(file as DownloadFile, fx.version)).toBe(url);
  });

  it('is the newest release page when the version is not a plain x.y.z', () => {
    for (const v of [...fx.not_a_version, null, undefined]) expect(downloadUrl('android_apk', v as string)).toBe(fx.latest);
  });
});
