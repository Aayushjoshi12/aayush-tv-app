const { app, BrowserWindow, Menu, shell, dialog } = require('electron');
const path = require('path');

const HOME = 'https://aayushlife.live/';
let mainWindow = null;

// Windows taskbar grouping / identity for the packaged app.
if (process.platform === 'win32') {
  app.setAppUserModelId('live.aayushlife.tv');
}
// Live streams should start playing without an extra click.
app.commandLine.appendSwitch('autoplay-policy', 'no-user-gesture-required');

function createWindow(url) {
  const win = new BrowserWindow({
    width: 1280,
    height: 800,
    minWidth: 900,
    minHeight: 560,
    title: 'Aayush TV',
    icon: path.join(__dirname, 'icon.png'),
    backgroundColor: '#0b0f17',
    autoHideMenuBar: true,
    webPreferences: {
      nodeIntegration: false,
      contextIsolation: true,
      sandbox: true,
    },
  });

  // Keep the window titled Aayush TV whatever page is showing.
  win.on('page-title-updated', (event) => event.preventDefault());

  win.loadURL(url || HOME);

  // Player/server pages that open in a new tab get their own app window,
  // so playback stays inside Aayush TV instead of jumping to a browser.
  win.webContents.setWindowOpenHandler(({ url: target }) => {
    if (/^https?:\/\//i.test(target)) {
      createWindow(target);
    } else {
      shell.openExternal(target);
    }
    return { action: 'deny' };
  });

  win.webContents.on('did-fail-load', (_event, errorCode, errorDescription, validatedURL) => {
    if (errorCode === -3) return; // aborted, e.g. a redirect superseded it
    dialog.showMessageBox(win, {
      type: 'warning',
      title: 'Aayush TV',
      message: 'Could not load the page.',
      detail: `${validatedURL}\n${errorDescription} (${errorCode})\n\nCheck your internet connection, then press Ctrl+R to retry.`,
      buttons: ['OK'],
    }).catch(() => {});
  });

  return win;
}

function buildMenu() {
  const template = [
    {
      label: 'Aayush TV',
      submenu: [
        {
          label: 'Home',
          accelerator: 'CmdOrCtrl+H',
          click: () => mainWindow && mainWindow.loadURL(HOME),
        },
        { type: 'separator' },
        { role: 'quit', label: 'Exit' },
      ],
    },
    {
      label: 'View',
      submenu: [
        { role: 'reload', label: 'Reload' },
        { role: 'forceReload', label: 'Force Reload' },
        { type: 'separator' },
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        { type: 'separator' },
        { role: 'togglefullscreen', label: 'Fullscreen' },
      ],
    },
    {
      label: 'Navigate',
      submenu: [
        {
          label: 'Back',
          accelerator: 'Alt+Left',
          click: () => {
            const wc = BrowserWindow.getFocusedWindow()?.webContents;
            if (wc && wc.navigationHistory.canGoBack()) wc.navigationHistory.goBack();
          },
        },
        {
          label: 'Forward',
          accelerator: 'Alt+Right',
          click: () => {
            const wc = BrowserWindow.getFocusedWindow()?.webContents;
            if (wc && wc.navigationHistory.canGoForward()) wc.navigationHistory.goForward();
          },
        },
      ],
    },
  ];
  Menu.setApplicationMenu(Menu.buildFromTemplate(template));
}

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    if (mainWindow) {
      if (mainWindow.isMinimized()) mainWindow.restore();
      mainWindow.focus();
    }
  });

  app.whenReady().then(() => {
    buildMenu();
    mainWindow = createWindow(HOME);
    mainWindow.on('closed', () => { mainWindow = null; });

    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0) {
        mainWindow = createWindow(HOME);
      }
    });
  });

  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') app.quit();
  });
}
