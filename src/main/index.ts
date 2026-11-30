/**
 * Electron main entry.
 *
 * Creates the BrowserWindow (with a hardened preload), then registers every IPC
 * handler as a thin router into `AppService`. All real logic lives in the
 * service + engines; this file only owns window lifecycle and IPC plumbing.
 */

import { app, BrowserWindow, dialog, ipcMain, shell } from 'electron';
import path from 'node:path';
import { AppService } from './service';
import { IPC } from '../shared/ipc';
import type {
  AiReviewCvRequest,
  ChatAskRequest,
  HighlightCvRequest,
  OpenExternalRequest,
  ParseCvRequest,
  PickFileRequest,
  ProfileSaveRequest,
  ProbeModelsRequest,
  ProviderHealthRequest,
  SaveCvRequest,
  SearchRunRequest,
  SourceSaveRequest
} from '../shared/ipc';

let win: BrowserWindow | null = null;
let service: AppService;

function createWindow(): void {
  win = new BrowserWindow({
    width: 1240,
    height: 820,
    minWidth: 940,
    minHeight: 640,
    title: 'GoToWork',
    backgroundColor: '#0b0e14',
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, '..', 'preload', 'index.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: false
    }
  });

  const devUrl = process.env.VITE_DEV_SERVER_URL;
  if (devUrl) {
    void win.loadURL(devUrl);
    win.webContents.openDevTools({ mode: 'detach' });
  } else {
    void win.loadFile(path.join(__dirname, '..', 'renderer', 'index.html'));
  }

  win.on('closed', () => {
    win = null;
  });
}

function registerIpc(): void {
  ipcMain.handle(IPC.cvParse, (_e, req: ParseCvRequest) => service.parseCv(req.filePath));
  ipcMain.handle(IPC.pickFile, async (_e, req: PickFileRequest) => {
    if (!win) return null;
    const options: Electron.OpenDialogOptions = {
      title: req.title ?? 'Choisir un fichier',
      properties: ['openFile'],
      filters: req.filters?.map((f) => ({ name: f.name, extensions: f.extensions }))
    };
    const res = await dialog.showOpenDialog(win, options);
    return res.canceled ? null : res.filePaths[0] ?? null;
  });
  ipcMain.handle(IPC.cvAiReview, (_e, req: AiReviewCvRequest) => service.aiReviewCv(req.cv));
  ipcMain.handle(IPC.cvAiHighlight, (_e, req: HighlightCvRequest) => service.highlightCv(req.cv));
  ipcMain.handle(IPC.cvGet, () => service.getCv());
  ipcMain.handle(IPC.cvSave, (_e, req: SaveCvRequest) => service.saveCv(req.cv));
  ipcMain.handle(IPC.cvClear, () => service.clearCv());

  ipcMain.handle(IPC.providerList, () => service.listProviders());
  ipcMain.handle(IPC.providerSave, (_e, p) => service.saveProvider(p));
  ipcMain.handle(IPC.providerRemove, (_e, id: string) => service.removeProvider(id));
  ipcMain.handle(IPC.providerSetActive, (_e, id: string) => service.setActiveProvider(id));
  ipcMain.handle(IPC.providerHealth, (_e, req: ProviderHealthRequest) =>
    service.providerHealth(req.providerId)
  );
  ipcMain.handle(IPC.providerProbeModels, (_e, req: ProbeModelsRequest) => service.probeModels(req.provider));
  ipcMain.handle(IPC.providerActiveHealth, () => service.activeProviderHealth());

  ipcMain.handle(IPC.profileGet, () => service.getProfile());
  ipcMain.handle(IPC.profileSave, (_e, req: ProfileSaveRequest) => service.saveProfile(req.profile));

  ipcMain.handle(IPC.searchRun, (_e, req: SearchRunRequest) => service.runSearch(req));
  ipcMain.on(
    IPC.searchApprove,
    (_e, payload: { runId: string; jobId: string; approved: boolean }) =>
      service.respondApproval(payload.runId, payload.jobId, payload.approved)
  );

  ipcMain.handle(IPC.sourceList, () => service.listSources());
  ipcMain.handle(IPC.sourceSave, (_e, req: SourceSaveRequest) => service.saveSource(req.source));
  ipcMain.handle(IPC.sourceRemove, (_e, id: string) => service.removeSource(id));

  ipcMain.handle(IPC.openExternal, async (_e, req: OpenExternalRequest) => {
    if (req.url && /^https?:\/\//i.test(req.url)) await shell.openExternal(req.url);
  });

  ipcMain.handle(IPC.chatAsk, (_e, req: ChatAskRequest) =>
    service.chatAsk(req.message, req.context)
  );
  ipcMain.handle(IPC.chatReset, () => service.chatReset());
}

app.whenReady().then(async () => {
  service = new AppService({
    userDataDir: app.getPath('userData'),
    onSearchStatus: (run) => {
      if (win && !win.isDestroyed()) win.webContents.send(IPC.searchStatus, run);
    },
    openUrl: (url) => shell.openExternal(url)
  });
  await service.init();
  registerIpc();
  createWindow();

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit();
});
