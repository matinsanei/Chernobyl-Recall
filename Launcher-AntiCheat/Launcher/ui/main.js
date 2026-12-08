const { app, BrowserWindow, ipcMain, Menu, Tray, nativeImage, shell } = require('electron');
const path = require('path');
const fs = require('fs');

let mainWindow;
let tray = null;
let isQuitting = false;

function showMainWindow() {
  if (!mainWindow || mainWindow.isDestroyed()) {
    createWindow();
    return;
  }
  if (!mainWindow.isVisible()) mainWindow.show();
  if (mainWindow.isMinimized()) mainWindow.restore();
  mainWindow.focus();
}

function createTray() {
  if (tray) return;
  const iconPath = path.join(__dirname, 'assets', 'icon.png');
  const icon = nativeImage.createFromPath(iconPath).resize({ width: 20, height: 20 });
  tray = new Tray(icon);
  tray.setToolTip('Chernobyl: Recall — Running in Background');
  const contextMenu = Menu.buildFromTemplate([
    { label: 'Open Chernobyl: Recall', click: () => showMainWindow() },
    { label: 'Hide to Tray', click: () => mainWindow && !mainWindow.isDestroyed() && mainWindow.hide() },
    { type: 'separator' },
    {
      label: 'Quit Launcher',
      click: () => {
        isQuitting = true;
        app.quit();
      }
    }
  ]);
  tray.setContextMenu(contextMenu);
  tray.on('click', () => showMainWindow());
  tray.on('double-click', () => showMainWindow());
}

function createWindow() {
  // Create the browser window
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 720,
    minWidth: 1024,
    minHeight: 576,
    frame: false,
    titleBarStyle: 'hidden',
    titleBarOverlay: {
      color: '#09090D',
      symbolColor: '#FFFFFF',
      height: 32
    },
    icon: path.join(__dirname, 'assets', 'icon.png'),
    webPreferences: {
      nodeIntegration: false,
      contextIsolation: true,
      nodeIntegrationInSubFrames: true,
      preload: path.join(__dirname, 'preload.js'),
      webSecurity: true,
      allowRunningInsecureContent: false
    },
    backgroundColor: '#09090D',
    show: false
  });

  // Load Vite dev server in development or dist-ui/index.html in production
  if (process.env.VITE_DEV_SERVER_URL) {
    mainWindow.loadURL(process.env.VITE_DEV_SERVER_URL);
  } else {
    mainWindow.loadFile(path.join('dist-ui', 'index.html'));
  }

  // Show window when ready
  mainWindow.once('ready-to-show', () => {
    mainWindow.show();
  });

  // Open DevTools in development
  if (process.env.NODE_ENV === 'development') {
    mainWindow.webContents.openDevTools({ mode: 'detach' });
  }

  // Deny unexpected new window / popup requests
  mainWindow.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));

  // Minimize to System Tray instead of quitting when user clicks X
  mainWindow.on('close', (event) => {
    if (!isQuitting) {
      event.preventDefault();
      mainWindow.hide();
    }
  });

  // Handle window closed
  mainWindow.on('closed', () => {
    mainWindow = null;
  });

  // Set application menu
  createApplicationMenu();
}

function createApplicationMenu() {
  const template = [
    {
      label: 'File',
      submenu: [
        {
          label: 'Exit',
          accelerator: 'CmdOrCtrl+Q',
          click: () => app.quit()
        }
      ]
    },
    {
      label: 'View',
      submenu: [
        {
          label: 'Reload',
          accelerator: 'CmdOrCtrl+R',
          click: () => {
            if (mainWindow && !mainWindow.isDestroyed()) mainWindow.reload();
          }
        },
        {
          label: 'Toggle Developer Tools',
          accelerator: process.platform === 'darwin' ? 'Alt+Command+I' : 'Ctrl+Shift+I',
          click: () => {
            if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.toggleDevTools();
          }
        },
        { type: 'separator' },
        {
          label: 'Toggle Full Screen',
          accelerator: process.platform === 'darwin' ? 'Ctrl+Command+F' : 'F11',
          click: () => {
            if (mainWindow && !mainWindow.isDestroyed()) {
              mainWindow.setFullScreen(!mainWindow.isFullScreen());
            }
          }
        }
      ]
    },
    {
      label: 'Help',
      submenu: [
        {
          label: 'Documentation',
          click: () => shell.openExternal('https://github.com/Chernobyl-Recall/docs')
        },
        { type: 'separator' },
        {
          label: 'About Chernobyl: Recall',
          click: () => {
            const aboutWindow = new BrowserWindow({
              width: 400,
              height: 300,
              parent: mainWindow,
              modal: true,
              frame: false,
              resizable: false,
              webPreferences: {
                nodeIntegration: false,
                contextIsolation: true
              }
            });
            aboutWindow.loadFile('about.html');
          }
        }
      ]
    }
  ];

  const menu = Menu.buildFromTemplate(template);
  Menu.setApplicationMenu(menu);
}

const ALLOWED_WINDOW_ACTIONS = new Set(['minimize', 'maximize', 'close']);

function isPlainObject(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function validateDirectoryPath(directory) {
  if (typeof directory !== 'string') {
    return { valid: false, error: 'Directory path must be a string' };
  }
  const trimmed = directory.trim();
  if (!trimmed || trimmed.includes('\0')) {
    return { valid: false, error: 'Invalid directory path' };
  }
  return { valid: true, resolvedDir: path.resolve(trimmed) };
}

// Handle window control events from renderer
ipcMain.on('window-control', (event, action) => {
  if (!mainWindow || mainWindow.isDestroyed()) return;
  if (typeof action !== 'string' || !ALLOWED_WINDOW_ACTIONS.has(action)) return;

  switch (action) {
    case 'minimize':
      mainWindow.minimize();
      break;
    case 'maximize':
      if (mainWindow.isMaximized()) {
        mainWindow.unmaximize();
      } else {
        mainWindow.maximize();
      }
      break;
    case 'close':
      mainWindow.close();
      break;
  }
});

// Handle game launch requests
ipcMain.on('launch-game', async (event, gameData) => {
  try {
    if (gameData !== undefined && !isPlainObject(gameData)) {
      event.reply('game-launch-status', {
        success: false,
        message: 'Invalid game launch payload'
      });
      return;
    }

    if (gameData && gameData.gameDirectory !== undefined) {
      const check = validateDirectoryPath(gameData.gameDirectory);
      if (!check.valid) {
        event.reply('game-launch-status', {
          success: false,
          message: check.error
        });
        return;
      }
    }

    console.log('Launching game with data:', gameData);

    // Here you would integrate with your actual game launching logic (use spawn with shell: false)
    // For now, just send back a success response
    event.reply('game-launch-status', {
      success: true,
      message: 'Game launch initiated'
    });
  } catch (error) {
    event.reply('game-launch-status', {
      success: false,
      message: `Failed to launch game: ${error.message}`
    });
  }
});

// Handle game directory verification
ipcMain.handle('verify-game-directory', async (event, directory) => {
  try {
    const check = validateDirectoryPath(directory);
    if (!check.valid) {
      return { valid: false, error: check.error };
    }

    const { resolvedDir } = check;
    if (!fs.existsSync(resolvedDir)) {
      return { valid: false, error: 'Directory does not exist' };
    }

    const stat = fs.statSync(resolvedDir);
    if (!stat.isDirectory()) {
      return { valid: false, error: 'Path is not a directory' };
    }

    // Check for common S.T.A.L.K.E.R. 2 files
    const requiredFiles = [
      'Stalker2.exe',
      'Engine',
      'Content'
    ];

    const missingFiles = [];
    for (const file of requiredFiles) {
      const filePath = path.join(resolvedDir, file);
      if (!fs.existsSync(filePath)) {
        missingFiles.push(file);
      }
    }

    if (missingFiles.length > 0) {
      return {
        valid: false,
        error: `Missing required files: ${missingFiles.join(', ')}`
      };
    }

    return { valid: true, directory: resolvedDir };
  } catch (error) {
    return { valid: false, error: error.message };
  }
});

// Handle settings save/load
ipcMain.handle('load-settings', async () => {
  const settingsPath = path.join(app.getPath('userData'), 'settings.json');
  const defaults = getDefaultSettings();

  try {
    if (fs.existsSync(settingsPath)) {
      const data = fs.readFileSync(settingsPath, 'utf8');
      const parsed = JSON.parse(data);
      if (!isPlainObject(parsed)) {
        return defaults;
      }
      return {
        ...defaults,
        ...parsed,
        network: { ...defaults.network, ...(isPlainObject(parsed.network) ? parsed.network : {}) },
        graphics: { ...defaults.graphics, ...(isPlainObject(parsed.graphics) ? parsed.graphics : {}) },
        anticheat: { ...defaults.anticheat, ...(isPlainObject(parsed.anticheat) ? parsed.anticheat : {}) },
        launcher: { ...defaults.launcher, ...(isPlainObject(parsed.launcher) ? parsed.launcher : {}) }
      };
    }
    return defaults;
  } catch (error) {
    console.error('Error loading settings:', error);
    return defaults;
  }
});

ipcMain.handle('save-settings', async (event, settings) => {
  if (!isPlainObject(settings)) {
    return { success: false, error: 'Settings must be a plain object' };
  }

  const userDataDir = app.getPath('userData');
  const settingsPath = path.join(userDataDir, 'settings.json');
  const tempPath = path.join(userDataDir, 'settings.json.tmp');

  try {
    fs.mkdirSync(userDataDir, { recursive: true });
    fs.writeFileSync(tempPath, JSON.stringify(settings, null, 2), 'utf8');
    fs.renameSync(tempPath, settingsPath);
    return { success: true };
  } catch (error) {
    console.error('Error saving settings:', error);
    return { success: false, error: error.message };
  }
});

function getDefaultSettings() {
  return {
    network: {
      masterServer: '127.0.0.1:17770',
      bandwidth: 1024,
      timeout: 10000,
      udpHolePunching: true
    },
    graphics: {
      gameDirectory: '',
      lumenQuality: 'disabled',
      shadowQuality: 'medium',
      texturePool: 2048
    },
    anticheat: {
      mode: 'active',
      memoryScan: true,
      packetValidation: true,
      behavioralAnalysis: false
    },
    launcher: {
      stripLumenGI: true,
      autoVerifySHA256: true
    }
  };
}

// App lifecycle
app.whenReady().then(() => {
  createTray();
  createWindow();
});

app.on('before-quit', () => {
  isQuitting = true;
});

app.on('window-all-closed', () => {
  // Keep running in System Tray in background mode
  if (isQuitting && process.platform !== 'darwin') {
    app.quit();
  }
});

app.on('activate', () => {
  showMainWindow();
});

// Prevent multiple instances
const gotTheLock = app.requestSingleInstanceLock();

if (!gotTheLock) {
  app.quit();
} else {
  app.on('second-instance', () => {
    showMainWindow();
  });
}