package app.holm.network

import org.junit.Assert.assertEquals
import org.junit.Test

class WebDavSyncClientTest {
    @Test
    fun parsesAndDeduplicatesOnlyHolmblobEntriesFromPropfind() {
        val xml = """
            <?xml version="1.0" encoding="utf-8"?>
            <D:multistatus xmlns:D="DAV:">
              <D:response><D:href>/holm/</D:href></D:response>
              <D:response><D:href>/holm/batch-001.holmblob</D:href></D:response>
              <D:response><D:href>/holm/notes.txt</D:href></D:response>
              <D:response><D:href>/holm/batch-001.holmblob</D:href></D:response>
              <D:response><D:href>/holm/batch-002.holmblob?rev=1</D:href></D:response>
            </D:multistatus>
        """.trimIndent()
        val parsed = WebDavSyncClient.parseBlobNamesFromPropfind(xml)
        assertEquals(listOf("batch-001.holmblob", "batch-002.holmblob"), parsed.map { it.name })
    }
}
