package app.holm

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import app.holm.ui.HolmRootApp
import app.holm.ui.HolmViewModel
import app.holm.ui.DropDataFormatPolicy
import app.holm.ui.DropDataSourcePayload
import app.holm.core.SafTreeImport
import kotlinx.coroutines.launch
import uniffi.holm_ffi.FfiHtmlExportMode

class MainActivity : ComponentActivity() {
    private val viewModel: HolmViewModel by viewModels {
        val app = application as HolmApplication
        HolmViewModel.Factory(
            engine = app.engine,
            llmClient = app.llmClient,
            shaperController = app.shaperController,
            syncCoordinator = app.syncCoordinator,
        )
    }

    private val hasCameraPermission = mutableStateOf(false)
    private var pendingExportContent: String? = null
    private var pendingExportBytes: ByteArray? = null

    private val cameraPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasCameraPermission.value = granted
    }

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (!granted) {
            viewModel.showBanner(getString(R.string.reminders_permission_denied))
        }
    }

    private val createTextDocLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("*/*"),
    ) { uri: Uri? ->
        val content = pendingExportContent
        pendingExportContent = null
        if (uri != null && content != null) {
            runCatching {
                contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(content.toByteArray(Charsets.UTF_8))
                }
                viewModel.showBanner(getString(R.string.export_success, uri.lastPathSegment ?: "file", content.length))
            }.onFailure { err ->
                viewModel.showBanner(err.message ?: "Export failed")
            }
        }
    }

    private val createBlobDocLauncher = registerForActivityResult(
        ActivityResultContracts.CreateDocument("application/octet-stream"),
    ) { uri: Uri? ->
        val bytes = pendingExportBytes
        pendingExportBytes = null
        if (uri != null && bytes != null) {
            runCatching {
                contentResolver.openOutputStream(uri)?.use { out ->
                    out.write(bytes)
                }
                viewModel.showBanner(getString(R.string.export_success, uri.lastPathSegment ?: "batch.holmblob", bytes.size))
            }.onFailure { err ->
                viewModel.showBanner(err.message ?: "Export failed")
            }
        }
    }

    private val openIslandFileLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri: Uri? ->
        if (uri != null) {
            runCatching {
                val text = contentResolver.openInputStream(uri)?.bufferedReader()?.use { it.readText() }.orEmpty()
                if (text.isNotBlank()) viewModel.previewImportContent(text)
            }.onFailure { err ->
                viewModel.showBanner(err.message ?: "Failed to read file")
            }
        }
    }

    private val openBlobFileLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri: Uri? ->
        if (uri != null) {
            lifecycleScope.launch {
                runCatching {
                    val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: ByteArray(0)
                    val summary = viewModel.syncCoordinator.importRawBlob(
                        fileName = uri.lastPathSegment ?: "imported.holmblob",
                        bytes = bytes,
                    )
                    viewModel.showBanner("Imported sync batch: ${summary.appliedOps} ops applied")
                    viewModel.refreshIslands()
                }.onFailure { err ->
                    viewModel.showBanner(err.message ?: "Failed to import sync batch")
                }
            }
        }
    }

    // Item112 D-PICKER-01: dedicated data->island pickers. Previously the
    // "choose data file / notes folder" buttons were both routed to the island
    // package importer (HTML/JSON preview). A null Uri is the system cancel
    // result and must stay silent; read/copy failures surface as a banner.
    private val openDataFileLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri: Uri? ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            runCatching {
                val name = SafTreeImport.displayName(this@MainActivity, uri)
                    ?: uri.lastPathSegment
                    ?: "data"
                val bytes = SafTreeImport.readDocumentBytes(this@MainActivity, uri)
                viewModel.setDataToIslandSource(
                    DropDataSourcePayload.Bytes(
                        data = bytes,
                        format = DropDataFormatPolicy.formatForFileName(name),
                        titleHint = DropDataFormatPolicy.titleHintForFileName(name),
                    ),
                )
            }.onFailure { err ->
                viewModel.showBanner(err.message ?: "Failed to read data file")
            }
        }
    }

    private val openDataFolderLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree(),
    ) { uri: Uri? ->
        if (uri == null) return@registerForActivityResult
        lifecycleScope.launch(kotlinx.coroutines.Dispatchers.IO) {
            runCatching {
                val staged = SafTreeImport.stageTree(this@MainActivity, uri)
                viewModel.setDataToIslandSource(
                    DropDataSourcePayload.MarkdownFolder(staged.root.absolutePath),
                )
            }.onFailure { err ->
                viewModel.showBanner(err.message ?: "Failed to read selected folder")
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        hasCameraPermission.value = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.CAMERA,
        ) == PackageManager.PERMISSION_GRANTED

        handleDeepLinkIntent(intent)

        setContent {
            HolmRootApp(
                viewModel = viewModel,
                hasCameraPermission = hasCameraPermission.value,
                onRequestCameraPermission = {
                    cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
                },
                onRequestNotificationPermission = {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                        notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                },
                onImportIslandFile = {
                    openIslandFileLauncher.launch(arrayOf("text/html", "application/json", "text/plain", "*/*"))
                },
                onPickDataFile = {
                    openDataFileLauncher.launch(DropDataFormatPolicy.pickerMimeTypes)
                },
                onPickDataFolder = {
                    openDataFolderLauncher.launch(null)
                },
                onExportHtml = { mode: FfiHtmlExportMode ->
                    lifecycleScope.launch {
                        val exported = viewModel.buildExportHtml(this@MainActivity, mode) ?: return@launch
                        pendingExportContent = exported.second
                        createTextDocLauncher.launch(exported.first)
                    }
                },
                onExportPackageJson = {
                    lifecycleScope.launch {
                        val exported = viewModel.buildExportPackageJson() ?: return@launch
                        pendingExportContent = exported.second
                        createTextDocLauncher.launch(exported.first)
                    }
                },
                onExportSyncBlob = { includeV2 ->
                    lifecycleScope.launch {
                        runCatching {
                            val pair = viewModel.syncCoordinator.prepareSingleBatchForExport(includeV2)
                            if (pair == null) {
                                viewModel.showBanner("No pending changes to export")
                            } else {
                                pendingExportBytes = pair.second
                                createBlobDocLauncher.launch(pair.first)
                            }
                        }.onFailure { err ->
                            viewModel.showBanner(err.message ?: "Export failed")
                        }
                    }
                },
                onImportSyncBlob = {
                    openBlobFileLauncher.launch(arrayOf("application/octet-stream", "*/*"))
                },
            )
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleDeepLinkIntent(intent)
    }

    private fun handleDeepLinkIntent(intent: Intent?) {
        val data = intent?.dataString ?: return
        if (data.startsWith("holm://", ignoreCase = true)) {
            viewModel.handleIncomingLink(data)
        }
    }
}
