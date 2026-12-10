package com.sonic3d.viewer

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONObject

data class NodeItem(val id: Int, val name: String, val visible: Boolean, val hasMesh: Boolean)
data class SceneInfo(
    val name: String = "Robotic_Arm_Assy",
    val vertices: Int = 0,
    val triangles: Int = 0,
    val dims: String = "",
    val selectedNode: Int? = null,
    val isolatedNode: Int? = null,
    val nodes: List<NodeItem> = emptyList(),
)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val incomingUri = extractIntentUri(intent)

        setContent {
            SonicViewerApp(
                initialUri = incomingUri,
                readUri = { uri -> readUriNameExtBytes(uri) }
            )
        }
    }

    private fun extractIntentUri(intent: Intent?): Uri? {
        if (intent == null) return null
        return when (intent.action) {
            Intent.ACTION_VIEW -> intent.data
            Intent.ACTION_SEND -> intent.getParcelableExtra(Intent.EXTRA_STREAM)
            else -> null
        }
    }

    private fun readUriNameExtBytes(uri: Uri): Triple<String, String, ByteArray>? {
        var displayName = "model.glb"
        contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                displayName = c.getString(0) ?: displayName
            }
        }
        val ext = displayName.substringAfterLast('.', "glb").lowercase()
        val bytes = contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return null
        return Triple(displayName.substringBeforeLast('.'), ext, bytes)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SonicViewerApp(
    initialUri: Uri?,
    readUri: (Uri) -> Triple<String, String, ByteArray>?,
) {
    var darkTheme by remember { mutableStateOf(false) }
    var renderMode by remember { mutableIntStateOf(0) }
    var isOrtho by remember { mutableStateOf(false) }
    var showBbox by remember { mutableStateOf(true) }
    var showGrid by remember { mutableStateOf(true) }
    var showOutline by remember { mutableStateOf(true) }
    var backfaceCull by remember { mutableStateOf(false) }
    var showShadows by remember { mutableStateOf(true) }
    var showSheet by remember { mutableStateOf(false) }
    var activeTab by remember { mutableIntStateOf(0) }
    var sceneInfo by remember { mutableStateOf(SceneInfo()) }
    var viewportRef by remember { mutableStateOf<SonicSurfaceView?>(null) }

    fun refreshSnapshot() {
        val h = viewportRef?.nativeHandle ?: 0L
        if (h == 0L) return
        val json = SonicBridge.nativeGetSceneSnapshotJson(h)
        runCatching {
            val obj = JSONObject(json)
            val arr = obj.optJSONArray("nodes")
            val list = buildList {
                if (arr != null) {
                    for (i in 0 until arr.length()) {
                        val n = arr.getJSONObject(i)
                        add(NodeItem(n.getInt("id"), n.getString("name"), n.getBoolean("visible"), n.getBoolean("has_mesh")))
                    }
                }
            }
            sceneInfo = SceneInfo(
                name = obj.optString("name", "Model"),
                vertices = obj.optInt("vertices", 0),
                triangles = obj.optInt("triangles", 0),
                dims = "W: %.2fm × H: %.2fm × D: %.2fm".format(
                    obj.optDouble("dim_x", 0.0),
                    obj.optDouble("dim_y", 0.0),
                    obj.optDouble("dim_z", 0.0),
                ),
                selectedNode = if (obj.isNull("selected_node")) null else obj.optInt("selected_node"),
                isolatedNode = if (obj.isNull("isolated_node")) null else obj.optInt("isolated_node"),
                nodes = list,
            )
        }
    }

    fun loadFromUri(uri: Uri) {
        val h = viewportRef?.nativeHandle ?: 0L
        if (h == 0L) return
        val payload = readUri(uri) ?: return
        SonicBridge.nativeLoadModelBytes(h, payload.first, payload.second, payload.third)
        refreshSnapshot()
        viewportRef?.requestRender()
    }

    val openDocLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument()
    ) { uri -> if (uri != null) loadFromUri(uri) }

    val colorScheme = if (darkTheme) {
        darkColorScheme(primary = Color(0xFF3B82F6), surface = Color(0xFF161B26))
    } else {
        lightColorScheme(primary = Color(0xFF2563EB), surface = Color(0xFFFFFFFF))
    }

    MaterialTheme(colorScheme = colorScheme) {
        Box(modifier = Modifier.fillMaxSize()) {
            // Full-screen Rust wgpu 3D Viewport
            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { ctx ->
                    SonicSurfaceView(
                        context = ctx,
                        onEngineReady = {
                            if (initialUri != null) loadFromUri(initialUri) else refreshSnapshot()
                        },
                        onPickChanged = { refreshSnapshot() }
                    ).also { viewportRef = it }
                }
            )

            // Floating Top Pill Toolbar
            Surface(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .statusBarsPadding()
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                shape = RoundedCornerShape(14.dp),
                tonalElevation = 4.dp,
                shadowElevation = 8.dp,
                color = MaterialTheme.colorScheme.surface.copy(alpha = 0.94f),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    IconButton(onClick = { openDocLauncher.launch(arrayOf("*/*")) }) {
                        Icon(Icons.Default.FolderOpen, contentDescription = "Open 3D File")
                    }
                    Text(
                        text = sceneInfo.name,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false).widthIn(max = 150.dp)
                    )
                    IconButton(onClick = {
                        viewportRef?.nativeHandle?.takeIf { it != 0L }?.let {
                            SonicBridge.nativeFocusOrReset(it)
                            viewportRef?.requestRender()
                        }
                    }) {
                        Icon(Icons.Default.CenterFocusStrong, contentDescription = "Reset Camera")
                    }
                    IconButton(onClick = {
                        darkTheme = !darkTheme
                        viewportRef?.nativeHandle?.takeIf { it != 0L }?.let {
                            SonicBridge.nativeSetTheme(it, darkTheme)
                            viewportRef?.requestRender()
                        }
                    }) {
                        Icon(
                            if (darkTheme) Icons.Default.LightMode else Icons.Default.DarkMode,
                            contentDescription = "Theme"
                        )
                    }
                    FilledTonalIconButton(onClick = {
                        refreshSnapshot()
                        showSheet = true
                    }) {
                        Icon(Icons.Default.Tune, contentDescription = "Inspector & Studio")
                    }
                }
            }

            // Bottom Quick Mode Pill
            Surface(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(bottom = 14.dp),
                shape = RoundedCornerShape(14.dp),
                shadowElevation = 8.dp,
                color = MaterialTheme.colorScheme.surface.copy(alpha = 0.94f),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    listOf(0 to "Lit", 1 to "Clay", 2 to "Wire").forEach { (id, label) ->
                        FilterChip(
                            selected = renderMode == id,
                            onClick = {
                                renderMode = id
                                viewportRef?.nativeHandle?.takeIf { it != 0L }?.let {
                                    SonicBridge.nativeSetRenderMode(it, id)
                                    viewportRef?.requestRender()
                                }
                            },
                            label = { Text(label) }
                        )
                    }
                    FilterChip(
                        selected = isOrtho,
                        onClick = {
                            isOrtho = !isOrtho
                            viewportRef?.nativeHandle?.takeIf { it != 0L }?.let {
                                SonicBridge.nativeSetProjection(it, isOrtho)
                                viewportRef?.requestRender()
                            }
                        },
                        label = { Text(if (isOrtho) "Ortho" else "Persp") }
                    )
                }
            }

            // Studio & Scene Inspector Bottom Sheet
            if (showSheet) {
                ModalBottomSheet(onDismissRequest = { showSheet = false }) {
                    TabRow(selectedTabIndex = activeTab) {
                        Tab(selected = activeTab == 0, onClick = { activeTab = 0 }, text = { Text("Studio") })
                        Tab(selected = activeTab == 1, onClick = { activeTab = 1 }, text = { Text("Scene") })
                        Tab(selected = activeTab == 2, onClick = { activeTab = 2 }, text = { Text("Info") })
                    }
                    Spacer(Modifier.height(12.dp))

                    when (activeTab) {
                        0 -> Column(
                            modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Text("Visual Overlays", fontWeight = FontWeight.SemiBold)
                            OverlayToggleRow("Bounding Box", showBbox) {
                                showBbox = it
                                viewportRef?.nativeHandle?.let { h -> SonicBridge.nativeSetOverlay(h, 0, it); viewportRef?.requestRender() }
                            }
                            OverlayToggleRow("World Grid", showGrid) {
                                showGrid = it
                                viewportRef?.nativeHandle?.let { h -> SonicBridge.nativeSetOverlay(h, 1, it); viewportRef?.requestRender() }
                            }
                            OverlayToggleRow("Selection Outline", showOutline) {
                                showOutline = it
                                viewportRef?.nativeHandle?.let { h -> SonicBridge.nativeSetOverlay(h, 2, it); viewportRef?.requestRender() }
                            }
                            OverlayToggleRow("Backface Culling", backfaceCull) {
                                backfaceCull = it
                                viewportRef?.nativeHandle?.let { h -> SonicBridge.nativeSetOverlay(h, 3, it); viewportRef?.requestRender() }
                            }
                            OverlayToggleRow("Soft Shadows", showShadows) {
                                showShadows = it
                                viewportRef?.nativeHandle?.let { h -> SonicBridge.nativeSetOverlay(h, 4, it); viewportRef?.requestRender() }
                            }
                            Spacer(Modifier.height(6.dp))
                            Text("Camera Presets", fontWeight = FontWeight.SemiBold)
                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                listOf(0 to "Front", 2 to "Top", 5 to "Right", 6 to "Iso").forEach { (id, lbl) ->
                                    OutlinedButton(onClick = {
                                        viewportRef?.nativeHandle?.let { h ->
                                            SonicBridge.nativeApplyCameraPreset(h, id)
                                            viewportRef?.requestRender()
                                        }
                                    }) { Text(lbl) }
                                }
                            }
                            Spacer(Modifier.height(18.dp))
                        }

                        1 -> LazyColumn(
                            modifier = Modifier.heightIn(max = 360.dp).padding(horizontal = 16.dp)
                        ) {
                            items(sceneInfo.nodes) { node ->
                                Row(
                                    modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically
                                ) {
                                    TextButton(
                                        onClick = {
                                            viewportRef?.nativeHandle?.let { h ->
                                                SonicBridge.nativeSelectNode(h, node.id)
                                                refreshSnapshot()
                                                viewportRef?.requestRender()
                                            }
                                        },
                                        modifier = Modifier.weight(1f)
                                    ) {
                                        Text(
                                            node.name,
                                            color = if (sceneInfo.selectedNode == node.id) MaterialTheme.colorScheme.primary
                                            else MaterialTheme.colorScheme.onSurface
                                        )
                                    }
                                    IconButton(onClick = {
                                        viewportRef?.nativeHandle?.let { h ->
                                            SonicBridge.nativeToggleIsolateNode(h, node.id)
                                            refreshSnapshot()
                                            viewportRef?.requestRender()
                                        }
                                    }) {
                                        Icon(Icons.Default.FilterCenterFocus, contentDescription = "Isolate")
                                    }
                                    IconButton(onClick = {
                                        viewportRef?.nativeHandle?.let { h ->
                                            SonicBridge.nativeToggleNodeVisibility(h, node.id)
                                            refreshSnapshot()
                                            viewportRef?.requestRender()
                                        }
                                    }) {
                                        Icon(
                                            if (node.visible) Icons.Default.Visibility else Icons.Default.VisibilityOff,
                                            contentDescription = "Visibility"
                                        )
                                    }
                                }
                            }
                        }

                        2 -> Column(
                            modifier = Modifier.padding(20.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp)
                        ) {
                            Text("Model: ${sceneInfo.name}", fontWeight = FontWeight.SemiBold)
                            Text("Vertices: ${sceneInfo.vertices}")
                            Text("Triangles: ${sceneInfo.triangles}")
                            Text("Dimensions: ${sceneInfo.dims}")
                            Spacer(Modifier.height(18.dp))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun OverlayToggleRow(label: String, checked: Boolean, onChecked: (Boolean) -> Unit) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween
    ) {
        Text(label)
        Switch(checked = checked, onCheckedChange = onChecked)
    }
}
