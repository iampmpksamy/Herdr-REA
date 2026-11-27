import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it } from 'vitest';
import { Api, ApiError, V2Raw } from './api';
import { CHUNK, FilesService, FsRoot, b64u, badName, inGitDir, writeRefusal } from './files';
import { Machine } from './wire';

const root: FsRoot = { key: 'v2:r1', label: 'Work', machineId: 'mc_01hzx4p0a8m3k6r9t2w5y7z1c6', root: 'r1', files: true, git: true, transfers: true };
const hubError = (status: number, code: string) => new ApiError(status, code, `${code} message`, { error: { code, message: `${code} message` } });

/** S14: Files and Changes use /api/v2 for every machine; every change is sent once with its own
 *  op_id and a fresh issued_at; a lost answer is "unknown", never retried (a commit included). */
describe('FilesService (S14)', () => {
  let calls: { method: string; path: string; body: any }[];
  let reply: (path: string, body: any) => Promise<V2Raw<any>>;
  let fs: FilesService;

  beforeEach(() => {
    calls = [];
    const api = {
      v2raw: (method: string, path: string, body: any) => {
        calls.push({ method, path, body });
        return reply(path, body);
      },
      v2: async (method: string, path: string, body: any) => {
        calls.push({ method, path, body });
        return (await reply(path, body)).body;
      },
      issuedAt: () => 1_795_000_000_000,
    };
    TestBed.configureTestingModule({ providers: [{ provide: Api, useValue: api }] });
    fs = TestBed.inject(FilesService);
  });

  it('roots come from v2 for every machine, with what the machine allows', async () => {
    reply = async () => ({ status: 200, body: { roots: [{ id: 'r1', label: 'Work' }], files: true, git: false, route: 'connector' }, etag: null });
    const m = { machine_id: root.machineId, route: 'hub-core', display_name: 'Hub' } as Machine;
    const r = await fs.roots(m);
    expect(calls[0].path).toBe(`/machines/${root.machineId}/files/roots`);
    expect(r).toEqual([{ ...root, git: false }]);
    reply = async () => ({ status: 200, body: { roots: [{ id: 'm07-1', label: '/srv/w' }], files: true, git: true, route: 'hub-core' }, etag: null });
    expect((await fs.roots(m))[0].transfers).toBe(false);
  });

  it('a change is sent once with the Hub op name, its own op_id and issued_at', async () => {
    reply = async () => ({ status: 200, body: { path: 'b.txt' }, etag: null });
    const r = await fs.change(root, 'delete', 'a.txt');
    expect(r).toEqual({ status: 'done', value: { path: 'b.txt' } });
    expect(calls).toHaveLength(1);
    expect(calls[0]).toMatchObject({ method: 'POST', path: `/machines/${root.machineId}/files/change`, body: { op: 'trash', root: 'r1', path: 'a.txt', issued_at: 1_795_000_000_000 } });
    expect(calls[0].body.op_id).toMatch(/^op_[0-9a-z]{26}$/);
    await fs.change(root, 'new-folder', 'd');
    expect(calls[1].body.op).toBe('mkdir');
    expect(calls[1].body.op_id).not.toBe(calls[0].body.op_id);
  });

  it('a commit whose answer is lost is unknown and is never sent again', async () => {
    reply = async () => ({ status: 202, body: { status: 'unknown', op_id: 'op_x' }, etag: null });
    expect(await fs.gitCommit(root, 'msg')).toEqual({ status: 'unknown' });
    reply = async () => {
      throw new ApiError(0, 'offline', 'Cannot reach the Hub');
    };
    expect(await fs.gitCommit(root, 'msg')).toEqual({ status: 'unknown' });
    reply = async () => {
      throw new ApiError(502, 'error', 'HTTP 502');
    };
    expect(await fs.gitCommit(root, 'msg'), 'a proxy page is not a refusal').toEqual({ status: 'unknown' });
    expect(calls).toHaveLength(3);
    reply = async () => ({ status: 200, body: { commit: 'abc1234' }, etag: null });
    expect(await fs.gitCommit(root, 'msg')).toEqual({ status: 'done', value: 'abc1234' });
    reply = async () => {
      throw hubError(422, 'invalid');
    };
    await expect(fs.gitCommit(root, 'msg')).rejects.toThrow('invalid message');
    expect(calls).toHaveLength(5);
  });

  it('uploads go in order in 256 KiB base64url chunks and abort on a failure', async () => {
    const data = new Uint8Array(CHUNK + 10).map((_, i) => i % 251);
    reply = async (_p, body) => ({ status: 200, body: body.step === 'begin' ? { transfer: 'tr_1' } : { ok: true }, etag: null });
    const r = await fs.upload(root, 'up/a.bin', new Blob([data]));
    expect(r.status).toBe('done');
    expect(calls.map((c) => c.body.step)).toEqual(['begin', 'chunk', 'chunk', 'finish']);
    expect(calls.map((c) => c.body.offset)).toEqual([undefined, 0, CHUNK, undefined]);
    expect(new Set(calls.map((c) => c.body.op_id)).size).toBe(4);
    expect(calls[1].body.data).toBe(b64u(data.subarray(0, CHUNK)));
    expect(calls[1].body.data).not.toMatch(/[+/=]/);
    calls = [];
    reply = async (_p, body) => {
      if (body.step === 'chunk') throw hubError(507, 'internal');
      return { status: 200, body: { transfer: 'tr_2' }, etag: null };
    };
    expect((await fs.upload(root, 'up/b.bin', new Blob([data]))).status).toBe('unknown');
    expect(calls.map((c) => c.body.step)).toEqual(['begin', 'chunk', 'abort']);
    await expect(fs.upload(root, 'x', { size: 26 * 1024 * 1024 } as Blob)).rejects.toThrow('25 MiB');
  });

  it('downloads are a same-origin link to the v2 route', () => {
    expect(fs.downloadUrl(root, 'dir/naïve.bin')).toBe(`/api/v2/machines/${root.machineId}/files/download?root=r1&path=dir%2Fna%C3%AFve.bin`);
  });

  it('names follow the Hub path rules on every machine', () => {
    for (const ok of ['a.txt', 'naïve', '.env', 'console', 'COM10']) expect(badName(ok)).toBeNull();
    for (const bad of ['', '.', '..', 'a/b', 'a\\b', 'a:b', 'CON', 'nul.txt', 'com1', 'x.', 'x ', 'a\u0001']) expect(badName(bad), bad).not.toBeNull();
  });

  it('nothing in .git is written: named, changed, moved or uploaded, before anything is sent (S14 review)', async () => {
    for (const bad of ['.git', '.GIT', '.Git', 'git~1', 'GIT~1', '.g\u200cit']) expect(badName(bad), bad).not.toBeNull();
    for (const ok of ['.gitignore', '.gitattributes', '.github', 'git', 'x.git']) expect(badName(ok), ok).toBeNull();
    expect(inGitDir('.git/config') && inGitDir('a/.GIT/x') && inGitDir('a\\git~1\\b')).toBe(true);
    expect(inGitDir('a/.github/x') || inGitDir('.gitignore') || inGitDir('')).toBe(false);
    reply = async () => ({ status: 200, body: {}, etag: null });
    await expect(fs.change(root, 'new-file', '.git/hooks/pre-commit')).rejects.toThrow('.git');
    await expect(fs.change(root, 'rename', 'a.txt', '.git/a.txt')).rejects.toThrow('.git');
    await expect(fs.change(root, 'delete', '.git')).rejects.toThrow('.git');
    await expect(fs.change(root, 'duplicate', 'sub/.GIT')).rejects.toThrow('.git');
    await expect(fs.upload(root, '.git/config', new Blob([new Uint8Array(3)]))).rejects.toThrow('.git');
    expect(calls).toHaveLength(0);
    await fs.change(root, 'new-file', '.gitignore');
    expect(calls).toHaveLength(1);
  });

  it('no HEAD and no upload temporary name is written, before anything is sent (S14 review round 2)', async () => {
    for (const bad of ['HEAD', 'head', 'Head', 'HE\u200cAD', '.x.rea-upload-tr_1', '.Y.REA-UPLOAD-z']) expect(badName(bad), bad).not.toBeNull();
    for (const ok of ['HEADS', 'head.txt', 'ORIG_HEAD', 'objects', 'config', 'rea-upload']) expect(badName(ok), ok).toBeNull();
    expect(writeRefusal('a/HEAD')).not.toBeNull();
    expect(writeRefusal('a/HEAD/b')).toBeNull();
    expect(writeRefusal('a/.f.rea-upload-tr_0a/x')).not.toBeNull();
    expect(writeRefusal('a/b.txt')).toBeNull();
    reply = async () => ({ status: 200, body: {}, etag: null });
    await expect(fs.change(root, 'new-file', 'sub/HEAD')).rejects.toThrow('HEAD');
    await expect(fs.change(root, 'rename', 'a.txt', 'head')).rejects.toThrow('HEAD');
    await expect(fs.change(root, 'rename', 'thesis.docx', '.f.rea-upload-tr_0a')).rejects.toThrow('reserved');
    await expect(fs.upload(root, 'HEAD', new Blob([new Uint8Array(3)]))).rejects.toThrow('HEAD');
    expect(calls).toHaveLength(0);
  });

  it('no commondir and no copy temporary name is written, before anything is sent (S14 review round 3)', async () => {
    for (const bad of ['commondir', 'CommonDir', 'common\u200ddir', '.x.rea-dup-0a', '.Y.REA-DUP-z']) expect(badName(bad), bad).not.toBeNull();
    for (const ok of ['commondirs', 'commondir.txt', 'a copy', 'rea-dup']) expect(badName(ok), ok).toBeNull();
    expect(writeRefusal('a/commondir')).not.toBeNull();
    expect(writeRefusal('a/commondir/b')).toBeNull();
    expect(writeRefusal('a/.b.rea-dup-00/c')).not.toBeNull();
    reply = async () => ({ status: 200, body: {}, etag: null });
    await expect(fs.change(root, 'new-file', 'sub/commondir')).rejects.toThrow('commondir');
    await expect(fs.change(root, 'rename', 'a.txt', '.a.rea-dup-1')).rejects.toThrow('reserved');
    await expect(fs.upload(root, 'x/Commondir', new Blob([new Uint8Array(3)]))).rejects.toThrow('commondir');
    expect(calls).toHaveLength(0);
  });

  it('b64u is base64url without padding', () => {
    expect(b64u(new Uint8Array([0xfb, 0xff]))).toBe('-_8');
    expect(b64u(new Uint8Array([]))).toBe('');
  });
});
