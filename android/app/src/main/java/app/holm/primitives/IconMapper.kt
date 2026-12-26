package app.holm.primitives

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.DirectionsRun
import androidx.compose.material.icons.automirrored.outlined.List
import androidx.compose.material.icons.automirrored.outlined.MenuBook
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.BarChart
import androidx.compose.material.icons.outlined.Bolt
import androidx.compose.material.icons.outlined.Bookmark
import androidx.compose.material.icons.outlined.CalendarToday
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Coffee
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.Flight
import androidx.compose.material.icons.outlined.FitnessCenter
import androidx.compose.material.icons.outlined.Folder
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material.icons.outlined.LocalCafe
import androidx.compose.material.icons.outlined.LocalFireDepartment
import androidx.compose.material.icons.outlined.Map
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.ShoppingCart
import androidx.compose.material.icons.outlined.StarBorder
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material.icons.outlined.Terrain
import androidx.compose.material.icons.outlined.WaterDrop
import androidx.compose.ui.graphics.vector.ImageVector

object IconMapper {
    fun fromSymbolName(name: String?): ImageVector {
        val key = (name ?: "").lowercase()
        return when {
            // Item109 canonical Gate-1 tokens (and the flight alias) emitted
            // by the shared IR normalization pipeline.
            key.contains("airplane") || key.contains("flight") -> Icons.Outlined.Flight
            key.contains("map") -> Icons.Outlined.Map
            key.contains("island") -> Icons.Outlined.Terrain
            key.contains("tag") -> Icons.Outlined.Tag
            key.contains("cup") || key.contains("coffee") || key.contains("mug") -> Icons.Outlined.LocalCafe
            key.contains("flame") || key.contains("streak") -> Icons.Outlined.LocalFireDepartment
            key.contains("wallet") || key.contains("yen") || key.contains("dollar") || key.contains("creditcard") -> Icons.Outlined.AccountBalanceWallet
            key.contains("plus") -> Icons.Outlined.Add
            key.contains("trash") || key.contains("delete") -> Icons.Outlined.Delete
            key.contains("pencil") || key.contains("edit") -> Icons.Outlined.Edit
            key.contains("chart") -> Icons.Outlined.BarChart
            key.contains("check") -> Icons.Outlined.CheckCircle
            key.contains("book") -> Icons.AutoMirrored.Outlined.MenuBook
            key.contains("drop") || key.contains("water") -> Icons.Outlined.WaterDrop
            key.contains("heart") -> Icons.Outlined.FavoriteBorder
            key.contains("dumbbell") || key.contains("figure.strengthtraining") -> Icons.Outlined.FitnessCenter
            key.contains("run") || key.contains("walk") -> Icons.AutoMirrored.Outlined.DirectionsRun
            key.contains("bell") || key.contains("alarm") -> Icons.Outlined.Notifications
            key.contains("calendar") -> Icons.Outlined.CalendarToday
            key.contains("clock") || key.contains("timer") -> Icons.Outlined.Schedule
            key.contains("sparkle") -> Icons.Outlined.AutoAwesome
            key.contains("bolt") -> Icons.Outlined.Bolt
            key.contains("star") -> Icons.Outlined.StarBorder
            key.contains("bookmark") -> Icons.Outlined.Bookmark
            key.contains("cart") -> Icons.Outlined.ShoppingCart
            key.contains("search") || key.contains("magnifyingglass") -> Icons.Outlined.Search
            key.contains("gear") -> Icons.Outlined.Settings
            key.contains("folder") -> Icons.Outlined.Folder
            key.contains("tray") -> Icons.Outlined.Inbox
            key.contains("house") || key.contains("home") -> Icons.Outlined.Home
            key.contains("arrow.clockwise") -> Icons.Outlined.Refresh
            key.contains("list") -> Icons.AutoMirrored.Outlined.List
            else -> Icons.Outlined.Coffee
        }
    }
}
