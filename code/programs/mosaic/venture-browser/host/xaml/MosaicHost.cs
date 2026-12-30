using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;
using Windows.UI.Core;

namespace Mosaic.Generated;

/// <summary>
/// Venture's package-owned adapter for the XAML project shell emitted by
/// Mosaic. Browser chrome remains generated from MIL/MLL/MSL; this adapter only
/// projects the shared Rust session and mounts its Direct2D pixels in the
/// generated content-surface slot.
/// </summary>
public static class MosaicHost
{
    private const double ViewportWidth = 1024;
    private const double ViewportHeight = 640;
    private static IntPtr browser;
    private static VentureContentSurface? contentSurface;
    private static int acceptanceReported;
    private static int interactionAcceptanceStarted;
    public static JsonElement? LastAuxiliaryDocument { get; private set; }
    public static JsonElement? LastBrowsingContextRequest { get; private set; }
    public static JsonElement? LastDownloadRequest { get; private set; }
    public static JsonElement? LastPrintRequest { get; private set; }
    public static JsonElement? LastShareRequest { get; private set; }
    public static JsonElement? LastPageInfoRequest { get; private set; }
    public static JsonElement? LastCancelledSubresources { get; private set; }
    public static event Action<JsonElement>? AuxiliaryDocumentRequested;
    public static event Action<JsonElement>? BrowsingContextRequested;
    public static event Action<JsonElement>? DownloadRequested;
    public static event Action<JsonElement>? PrintRequested;
    public static event Action<JsonElement>? ShareRequested;
    public static event Action<JsonElement>? PageInfoRequested;
    public static event Action<JsonElement>? SubresourcesCancelled;
    public static JsonElement? LastFilePickerRequest { get; private set; }
    public static event Action<JsonElement>? FilePickerRequested;

    public static bool SubmitPickedFile(
        string key,
        string opaqueId,
        string displayName,
        string? mediaType,
        byte[] bytes,
        bool append = false)
    {
        EnsureBrowser();
        var changed = browser != IntPtr.Zero
            && Native.ControlFile(
                browser, key, opaqueId, displayName, mediaType, bytes, (nuint)bytes.Length,
                append ? (byte)1 : (byte)0) != 0;
        if (changed)
        {
            contentSurface?.Refresh();
        }
        return changed;
    }
    private const uint WmKeyDown = 0x0100;
    private const uint WmKeyUp = 0x0101;
    private const int EnterKeyDownLParam = 0x001C0001;
    private const int EnterKeyUpLParam = unchecked((int)0xC01C0001);

    [DllImport("user32.dll")]
    private static extern IntPtr GetFocus();

    [DllImport("user32.dll", EntryPoint = "PostMessageW", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool PostMessage(
        IntPtr windowHandle,
        uint message,
        IntPtr wordParameter,
        IntPtr longParameter);

    public static string ApplyProps(VentureChrome component)
    {
        try
        {
            return MountBrowser(component);
        }
        catch (Exception error)
        {
            // The generated shell turns this into status text and keeps the
            // window open, so record it where an acceptance run can read it.
            // Only the type: a message can name a file path or a URL.
            if (AcceptancePhaseReporting)
            {
                ReportAcceptancePhase($"apply-props-failed: {error.GetType().Name}");
                if (error is DllNotFoundException)
                {
                    ReportMissingBridge();
                }
            }
            throw;
        }
    }

    // A DllNotFoundException does not say which half is missing. "False" means
    // the bridge was never put beside the executable; "True" means it is there
    // and something it depends on could not be loaded. Only the file name is
    // recorded, never a folder.
    private static void ReportMissingBridge()
    {
        var file = Native.Library + ".dll";
        var beside = System.IO.File.Exists(
            System.IO.Path.Combine(AppContext.BaseDirectory, file));
        ReportAcceptancePhase($"native-load-failed file={file} beside-exe={beside}");
    }

    private static string MountBrowser(VentureChrome component)
    {
        ReportAcceptancePhase("apply-props-entered");
        EnsureBrowser();
        if (browser == IntPtr.Zero)
        {
            return "Status: Venture native bridge is unavailable";
        }
        ReportAcceptancePhase("browser-created");

        contentSurface ??= new VentureContentSurface(component);
        component.ContentSurface = contentSurface;
        ReportAcceptancePhase("content-surface-mounted");
        var status = ApplyResponse(component, Native.Decode(Native.ApplyProps(browser)));
        ReportAcceptancePhase("props-applied");
        contentSurface.Refresh();
        return status;
    }

    public static string HandleEvent(VentureChrome component, VentureChromeEvent ev)
    {
        EnsureBrowser();
        if (browser == IntPtr.Zero)
        {
            return "Status: Venture native bridge is unavailable";
        }

        string? value = ev is VentureChromeEvent.AddressChange addressChange
            ? addressChange.Value
            : null;
        var response = Native.Decode(Native.HandleEvent(browser, ev.MosaicName, value));
        ConsumeEffect(response);
        var status = ApplyResponse(component, response);
        lastEventStatus = response is null
            ? $"{ev.MosaicName}: no bridge response"
            : $"{ev.MosaicName}: {status}";
        contentSurface?.Refresh();
        return status;
    }

    // The outcome of the most recent chrome event, kept for acceptance
    // diagnostics: it carries the bridge's `error` when the core rejected one.
    private static string? lastEventStatus;

    private static void ConsumeEffect(JsonDocument? response)
    {
        if (response is null
            || !response.RootElement.TryGetProperty("effect", out var effect)
            || !effect.TryGetProperty("type", out var type))
        {
            return;
        }
        if (type.GetString() == "open-auxiliary-document"
            && effect.TryGetProperty("document", out var document))
        {
            var retained = document.Clone();
            LastAuxiliaryDocument = retained;
            AuxiliaryDocumentRequested?.Invoke(retained);
        }
        else if (type.GetString() == "open-browsing-context")
        {
            var retained = effect.Clone();
            LastBrowsingContextRequest = retained;
            BrowsingContextRequested?.Invoke(retained);
        }
        else if (type.GetString() == "download")
        {
            var retained = effect.Clone();
            LastDownloadRequest = retained;
            DownloadRequested?.Invoke(retained);
        }
        else if (type.GetString() == "print")
        {
            var retained = effect.Clone();
            LastPrintRequest = retained;
            PrintRequested?.Invoke(retained);
        }
        else if (type.GetString() == "share")
        {
            var retained = effect.Clone();
            LastShareRequest = retained;
            ShareRequested?.Invoke(retained);
        }
        else if (type.GetString() == "page-info")
        {
            var retained = effect.Clone();
            LastPageInfoRequest = retained;
            PageInfoRequested?.Invoke(retained);
        }
        else if (type.GetString() == "cancel-subresources"
            && effect.TryGetProperty("requests", out var requests))
        {
            var retained = requests.Clone();
            LastCancelledSubresources = retained;
            SubresourcesCancelled?.Invoke(retained);
        }
        else if (type.GetString() == "write-clipboard"
            && effect.TryGetProperty("text", out var text))
        {
            var package = new DataPackage();
            package.SetText(text.GetString() ?? string.Empty);
            Clipboard.SetContent(package);
        }
    }

    public static void RunInteractionAcceptance(Window window, VentureChrome component)
    {
        var markerPath = Environment.GetEnvironmentVariable(
            "VENTURE_BROWSER_INTERACTION_ACCEPTANCE_PATH");
        var targetUrl = Environment.GetEnvironmentVariable("VENTURE_BROWSER_INTERACTION_URL");
        var linkUrl = Environment.GetEnvironmentVariable(
            "VENTURE_BROWSER_INTERACTION_LINK_URL");
        var failureUrl = Environment.GetEnvironmentVariable(
            "VENTURE_BROWSER_INTERACTION_FAILURE_URL");
        var startUrl = Environment.GetEnvironmentVariable("VENTURE_START_URL");
        if (string.IsNullOrWhiteSpace(markerPath)
            || string.IsNullOrWhiteSpace(targetUrl)
            || string.IsNullOrWhiteSpace(linkUrl)
            || string.IsNullOrWhiteSpace(failureUrl)
            || string.IsNullOrWhiteSpace(startUrl)
            || System.Threading.Interlocked.Exchange(ref interactionAcceptanceStarted, 1) != 0)
        {
            return;
        }

        component.Loaded += async (_, _) =>
        {
            try
            {
                var addressInput = await FindAutomationElementAsync<TextBox>(
                    component, "address-input");
                var backButton = await FindAutomationElementAsync<Button>(component, "back-button");
                var forwardButton = await FindAutomationElementAsync<Button>(
                    component, "forward-button");
                var homeButton = await FindAutomationElementAsync<Button>(component, "home-button");
                var reloadButton = await FindAutomationElementAsync<Button>(
                    component, "reload-button");
                var stopButton = await FindAutomationElementAsync<Button>(
                    component, "stop-button");
                var bookmarkButton = await FindAutomationElementAsync<Button>(
                    component, "bookmark-button");
                var bookmarksButton = await FindAutomationElementAsync<Button>(
                    component, "bookmarks-button");
                var historyButton = await FindAutomationElementAsync<Button>(
                    component, "history-button");
                var copyAddressButton = await FindAutomationElementAsync<Button>(
                    component, "copy-address-button");
                var openPageButton = await FindAutomationElementAsync<Button>(
                    component, "open-page-button");
                var savePageButton = await FindAutomationElementAsync<Button>(
                    component, "save-page-button");
                var printPageButton = await FindAutomationElementAsync<Button>(
                    component, "print-page-button");
                var sharePageButton = await FindAutomationElementAsync<Button>(
                    component, "share-page-button");
                var pageInfoButton = await FindAutomationElementAsync<Button>(
                    component, "page-info-button");
                var zoomResetButton = await FindAutomationElementAsync<Button>(
                    component, "zoom-reset-button");
                var zoomInButton = await FindAutomationElementAsync<Button>(
                    component, "zoom-in-button");
                var viewSourceButton = await FindAutomationElementAsync<Button>(
                    component, "view-source-button");
                var goButton = await FindAutomationElementAsync<Button>(component, "go-button");
                if (addressInput is null
                    || backButton is null
                    || forwardButton is null
                    || homeButton is null
                    || reloadButton is null
                    || stopButton is null
                    || bookmarkButton is null
                    || bookmarksButton is null
                    || historyButton is null
                    || copyAddressButton is null
                    || openPageButton is null
                    || savePageButton is null
                    || printPageButton is null
                    || sharePageButton is null
                    || pageInfoButton is null
                    || zoomResetButton is null
                    || zoomInButton is null
                    || viewSourceButton is null
                    || goButton is null)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native controls not found",
                    });
                    return;
                }

                if (!await WaitForControlStateAsync(
                    () => !backButton.IsEnabled
                        && !forwardButton.IsEnabled
                        && reloadButton.IsEnabled
                        && !stopButton.IsEnabled
                        && goButton.IsEnabled
                        && !addressInput.IsReadOnly))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "initial native navigation control state did not match",
                    });
                    return;
                }

                var invokeProvider = new ButtonAutomationPeer(goButton) as IInvokeProvider;
                if (invokeProvider is null)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Go automation provider unavailable",
                    });
                    return;
                }

                _ = addressInput.Focus(FocusState.Programmatic);
                addressInput.Text = targetUrl;
                for (var remaining = 20; remaining >= 0; remaining--)
                {
                    if (string.Equals(component.Address, targetUrl, StringComparison.Ordinal))
                    {
                        break;
                    }
                    await System.Threading.Tasks.Task.Delay(50);
                }
                if (!string.Equals(component.Address, targetUrl, StringComparison.Ordinal))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        error = "native address edit did not dispatch",
                    });
                    return;
                }
                invokeProvider.Invoke();
                if (!await WaitForPageAsync(
                    component, targetUrl, "Venture interaction acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "navigation state did not update",
                    });
                    return;
                }

                if (!await WaitForControlStateAsync(
                    () => backButton.IsEnabled && !forwardButton.IsEnabled))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native navigation controls did not update after navigation",
                    });
                    return;
                }
                (new ButtonAutomationPeer(historyButton) as IInvokeProvider)?.Invoke();
                if (!await WaitForControlStateAsync(
                    () => component.HistoryOpen
                        && component.HistoryLabel == "History (2)"
                        && component.HistoryPosition == "2 of 2"
                        && component.HistoryTitle == "Venture interaction acceptance"
                        && component.HistoryAddress == targetUrl))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native history catalog did not expose shared traversal state",
                    });
                    return;
                }
                var historyCloseButton = await FindAutomationElementAsync<Button>(
                    component, "history-close-button");
                (historyCloseButton is null
                    ? null
                    : new ButtonAutomationPeer(historyCloseButton) as IInvokeProvider)?.Invoke();
                if (historyCloseButton is null
                    || !await WaitForControlStateAsync(() => !component.HistoryOpen))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native history catalog did not close through shared state",
                    });
                    return;
                }
                var bookmarkProvider = new ButtonAutomationPeer(bookmarkButton) as IInvokeProvider;
                bookmarkProvider?.Invoke();
                if (bookmarkProvider is null
                    || !await WaitForControlStateAsync(
                        () => component.BookmarkLabel == "Remove Bookmark"
                            && component.BookmarksLabel == "Bookmarks (1)"
                            && bookmarksButton.IsEnabled))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native bookmark catalog did not receive the durable entry",
                    });
                    return;
                }
                (new ButtonAutomationPeer(bookmarksButton) as IInvokeProvider)?.Invoke();
                if (!await WaitForControlStateAsync(
                    () => component.BookmarksOpen
                        && component.BookmarksPosition == "1 of 1"
                        && component.BookmarksAddress == targetUrl))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native bookmark catalog did not open shared selection state",
                    });
                    return;
                }
                var bookmarksCloseButton = await FindAutomationElementAsync<Button>(
                    component, "bookmarks-close-button");
                (bookmarksCloseButton is null
                    ? null
                    : new ButtonAutomationPeer(bookmarksCloseButton) as IInvokeProvider)?.Invoke();
                if (bookmarksCloseButton is null
                    || !await WaitForControlStateAsync(() => !component.BookmarksOpen))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native bookmark catalog did not close through shared state",
                    });
                    return;
                }
                var copyAddressProvider = new ButtonAutomationPeer(copyAddressButton)
                    as IInvokeProvider;
                copyAddressProvider?.Invoke();
                var copiedAddress = string.Empty;
                for (var remaining = 20; remaining >= 0; remaining--)
                {
                    var clipboard = Clipboard.GetContent();
                    if (clipboard.Contains(StandardDataFormats.Text))
                    {
                        copiedAddress = await clipboard.GetTextAsync();
                    }
                    if (string.Equals(copiedAddress, targetUrl, StringComparison.Ordinal))
                    {
                        break;
                    }
                    await System.Threading.Tasks.Task.Delay(50);
                }
                if (copyAddressProvider is null
                    || !string.Equals(copiedAddress, targetUrl, StringComparison.Ordinal))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        copiedAddress,
                        error = "native Copy Address effect did not write the committed URL",
                    });
                    return;
                }
                var openPageProvider = new ButtonAutomationPeer(openPageButton)
                    as IInvokeProvider;
                openPageProvider?.Invoke();
                if (openPageProvider is null
                    || !await WaitForControlStateAsync(
                        () => LastBrowsingContextRequest is { } request
                            && request.GetProperty("target").GetString() == "_blank"
                            && request.GetProperty("noopener").GetBoolean()
                            && request.GetProperty("request").GetProperty("url").GetString()
                                == targetUrl))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Open in New Window effect did not preserve the committed URL",
                    });
                    return;
                }
                var savePageProvider = new ButtonAutomationPeer(savePageButton)
                    as IInvokeProvider;
                savePageProvider?.Invoke();
                if (savePageProvider is null
                    || !await WaitForControlStateAsync(
                        () => LastDownloadRequest is { } download
                            && download.GetProperty("request").GetProperty("url").GetString()
                                == targetUrl))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Save Page effect did not preserve the committed URL",
                    });
                    return;
                }
                var printPageProvider = new ButtonAutomationPeer(printPageButton)
                    as IInvokeProvider;
                printPageProvider?.Invoke();
                if (printPageProvider is null
                    || !await WaitForControlStateAsync(
                        () => LastPrintRequest is { } print
                            && print.GetProperty("address").GetString() == targetUrl
                            && print.GetProperty("title").GetString()
                                == "Venture interaction acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Print Page effect did not preserve page identity",
                    });
                    return;
                }
                var sharePageProvider = new ButtonAutomationPeer(sharePageButton)
                    as IInvokeProvider;
                sharePageProvider?.Invoke();
                if (sharePageProvider is null
                    || !await WaitForControlStateAsync(
                        () => LastShareRequest is { } share
                            && share.GetProperty("address").GetString() == targetUrl
                            && share.GetProperty("title").GetString()
                                == "Venture interaction acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Share Page effect did not preserve page identity",
                    });
                    return;
                }
                var pageInfoProvider = new ButtonAutomationPeer(pageInfoButton)
                    as IInvokeProvider;
                pageInfoProvider?.Invoke();
                if (pageInfoProvider is null
                    || !await WaitForControlStateAsync(
                        () => LastPageInfoRequest is { } pageInfo
                            && pageInfo.GetProperty("requestedAddress").GetString() == targetUrl
                            && pageInfo.GetProperty("address").GetString() == targetUrl
                            && pageInfo.GetProperty("title").GetString()
                                == "Venture interaction acceptance"
                            && pageInfo.GetProperty("status").GetInt32() == 200))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Page Information effect did not preserve response identity",
                    });
                    return;
                }
                var zoomInProvider = new ButtonAutomationPeer(zoomInButton) as IInvokeProvider;
                zoomInProvider?.Invoke();
                if (zoomInProvider is null
                    || !await WaitForControlStateAsync(
                        () => zoomResetButton.Content?.ToString() == "125%"))
                {
                    // Report what the host actually saw, so a failure says
                    // whether the click never reached the core (Zoom In
                    // disabled, status unchanged), the core rejected it
                    // (status carries the error), or the label never bound.
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        statusText = component.StatusText,
                        zoomLabel = zoomResetButton.Content?.ToString(),
                        zoomInEnabled = zoomInButton.IsEnabled,
                        zoomInvoked = zoomInProvider is not null,
                        lastEvent = lastEventStatus,
                        error = "native page zoom did not reflow through shared state",
                    });
                    return;
                }
                var viewSourceProvider = new ButtonAutomationPeer(viewSourceButton)
                    as IInvokeProvider;
                viewSourceProvider?.Invoke();
                if (viewSourceProvider is null
                    || !await WaitForControlStateAsync(
                        () => LastAuxiliaryDocument is { } document
                            && document.GetProperty("address").GetString()
                                == $"view-source:{targetUrl}"
                            && document.GetProperty("html").GetString()?.Contains(
                                "&lt;title&gt;Venture interaction acceptance&lt;/title&gt;",
                                StringComparison.Ordinal) == true))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native View Source effect did not preserve retained source",
                    });
                    return;
                }
                var expectedSource = component.ViewSourceContent;
                var copySourceButton = await FindAutomationElementAsync<Button>(
                    component, "view-source-copy-button");
                var copySourceProvider = copySourceButton is null
                    ? null
                    : new ButtonAutomationPeer(copySourceButton) as IInvokeProvider;
                copySourceProvider?.Invoke();
                var copiedSource = string.Empty;
                for (var remaining = 20; remaining >= 0; remaining--)
                {
                    var clipboard = Clipboard.GetContent();
                    if (clipboard.Contains(StandardDataFormats.Text))
                    {
                        copiedSource = await clipboard.GetTextAsync();
                    }
                    if (string.Equals(copiedSource, expectedSource, StringComparison.Ordinal)
                        && component.ViewSourceOpen
                        && component.StatusText == "Page source copied")
                    {
                        break;
                    }
                    await System.Threading.Tasks.Task.Delay(50);
                }
                if (copySourceProvider is null
                    || !string.Equals(copiedSource, expectedSource, StringComparison.Ordinal)
                    || !component.ViewSourceOpen
                    || component.StatusText != "Page source copied")
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Copy Source did not preserve exact retained source",
                    });
                    return;
                }
                var backProvider = new ButtonAutomationPeer(backButton) as IInvokeProvider;
                if (backProvider is null)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Back automation provider unavailable",
                    });
                    return;
                }
                backProvider.Invoke();
                if (!await WaitForPageAsync(component, startUrl, "Venture launch acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "back navigation state did not update",
                    });
                    return;
                }

                if (!await WaitForControlStateAsync(
                    () => !backButton.IsEnabled && forwardButton.IsEnabled))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native navigation controls did not update after Back",
                    });
                    return;
                }
                var forwardProvider = new ButtonAutomationPeer(forwardButton) as IInvokeProvider;
                if (forwardProvider is null)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Forward automation provider unavailable",
                    });
                    return;
                }
                forwardProvider.Invoke();
                if (!await WaitForPageAsync(
                    component, targetUrl, "Venture interaction acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "forward navigation state did not update",
                    });
                    return;
                }

                if (!await WaitForControlStateAsync(
                    () => backButton.IsEnabled && !forwardButton.IsEnabled))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native navigation controls did not update after Forward",
                    });
                    return;
                }

                if (!await WaitForControlStateAsync(() => reloadButton.IsEnabled))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Reload button did not become enabled",
                    });
                    return;
                }
                var reloadProvider = new ButtonAutomationPeer(reloadButton) as IInvokeProvider;
                if (reloadProvider is null)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Reload automation provider unavailable",
                    });
                    return;
                }
                reloadProvider.Invoke();
                if (!await WaitForPageAsync(component, targetUrl, "Venture reload acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "reload state did not update",
                    });
                    return;
                }

                if (!await WaitForControlStateAsync(() => homeButton.IsEnabled))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Home button did not become enabled",
                    });
                    return;
                }
                var homeProvider = new ButtonAutomationPeer(homeButton) as IInvokeProvider;
                if (homeProvider is null)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native Home automation provider unavailable",
                    });
                    return;
                }
                homeProvider.Invoke();
                if (!await WaitForPageAsync(component, startUrl, "Venture launch acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "home navigation state did not update",
                    });
                    return;
                }

                _ = addressInput.Focus(FocusState.Programmatic);
                addressInput.Text = targetUrl;
                for (var remaining = 20; remaining >= 0; remaining--)
                {
                    if (string.Equals(component.Address, targetUrl, StringComparison.Ordinal))
                    {
                        break;
                    }
                    await System.Threading.Tasks.Task.Delay(50);
                }
                if (!string.Equals(component.Address, targetUrl, StringComparison.Ordinal)
                    || !CommitAddressWithEnter(addressInput))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        error = "native address Enter event unavailable",
                    });
                    return;
                }
                if (!await WaitForPageAsync(component, targetUrl, "Venture commit acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "native address commit did not navigate",
                    });
                    return;
                }
                homeProvider.Invoke();
                if (!await WaitForPageAsync(component, startUrl, "Venture launch acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "home after address commit did not update",
                    });
                    return;
                }

                if (contentSurface is null || !contentSurface.RunFocusAcceptance())
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native content surface did not receive focus",
                    });
                    return;
                }

                if (!contentSurface.RunWheelAcceptance())
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native wheel did not scroll the shared viewport",
                    });
                    return;
                }

                if (!contentSurface.RunScrollbarAcceptance())
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native scrollbar did not project shared viewport geometry",
                    });
                    return;
                }

                if (!contentSurface.RunKeyboardAcceptance())
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native End key did not scroll the shared viewport",
                    });
                    return;
                }

                if (!contentSurface.RunHoverAcceptance(linkUrl))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        statusText = component.StatusText,
                        error = "native link hover did not project status and hand cursor",
                    });
                    return;
                }

                if (!contentSurface.RunPointerAcceptance())
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native surface link did not activate",
                    });
                    return;
                }
                if (!await WaitForPageAsync(component, linkUrl, "Venture link acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "native surface link did not navigate",
                    });
                    return;
                }

                if (!contentSurface.RunHistoryKeyboardAcceptance(VirtualKey.Left))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "Alt-Left did not dispatch shared history",
                    });
                    return;
                }
                if (!await WaitForPageAsync(component, startUrl, "Venture launch acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "Alt-Left did not navigate shared history",
                    });
                    return;
                }

                if (!contentSurface.RunHistoryKeyboardAcceptance(VirtualKey.Right))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "Alt-Right did not dispatch shared history",
                    });
                    return;
                }
                if (!await WaitForPageAsync(component, linkUrl, "Venture link acceptance"))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        error = "Alt-Right did not navigate shared history",
                    });
                    return;
                }

                if (contentSurface is null || !await contentSurface.RunResizeAcceptance())
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        error = "native surface resize did not reflow the shared viewport",
                    });
                    return;
                }

                _ = addressInput.Focus(FocusState.Programmatic);
                addressInput.Text = failureUrl;
                for (var remaining = 20; remaining >= 0; remaining--)
                {
                    if (string.Equals(component.Address, failureUrl, StringComparison.Ordinal))
                    {
                        break;
                    }
                    await System.Threading.Tasks.Task.Delay(50);
                }
                if (!string.Equals(component.Address, failureUrl, StringComparison.Ordinal)
                    || !CommitAddressWithEnter(addressInput))
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        error = "failed-navigation native address Enter event unavailable",
                    });
                    return;
                }
                if (!await WaitForFailedNavigationAsync(
                    component, failureUrl, "Venture link acceptance")
                    || !backButton.IsEnabled
                    || forwardButton.IsEnabled)
                {
                    WriteInteractionResult(markerPath, new
                    {
                        backend = "xaml",
                        status = "error",
                        address = component.Address,
                        pageTitle = component.PageTitle,
                        statusText = component.StatusText,
                        error = "failed navigation did not preserve the shared browser transaction",
                    });
                    return;
                }

                WriteInteractionResult(markerPath, new
                {
                    backend = "xaml",
                    status = "interacted",
                    controls = "back-forward-reload-home",
                    addressCommit = "native-return",
                    navigationState = "native-disabled-transitions",
                    failedNavigation = "transaction-retained",
                    failureStatus = component.StatusText,
                    failureAddress = failureUrl,
                    surfaceFocus = "native",
                    surfaceWheel = "scroll",
                    surfaceScrollbar = "native-projection",
                    surfaceKeyboard = "document-end",
                    surfaceHistory = "back-forward",
                    surfacePointer = "link",
                    surfaceHover = "status-and-cursor",
                    surfaceResize = "native-reflow",
                    surfaceRepaint = "resized-frame",
                    reloadTitle = "Venture reload acceptance",
                    homeAddress = startUrl,
                    targetAddress = targetUrl,
                    linkAddress = linkUrl,
                    pageTitle = component.PageTitle,
                });
            }
            catch (Exception ex)
            {
                WriteInteractionResult(markerPath, new
                {
                    backend = "xaml",
                    status = "error",
                    error = ex.ToString(),
                });
            }
        };
    }

    private static bool CommitAddressWithEnter(TextBox addressInput)
    {
        if (addressInput.FocusState == FocusState.Unfocused)
        {
            return false;
        }
        var focusHandle = GetFocus();
        return focusHandle != IntPtr.Zero
            && PostMessage(
                focusHandle,
                WmKeyDown,
                (IntPtr)(int)VirtualKey.Enter,
                (IntPtr)EnterKeyDownLParam)
            && PostMessage(
                focusHandle,
                WmKeyUp,
                (IntPtr)(int)VirtualKey.Enter,
                (IntPtr)EnterKeyUpLParam);
    }

    private static async System.Threading.Tasks.Task<bool> WaitForPageAsync(
        VentureChrome component,
        string address,
        string pageTitle)
    {
        for (var remaining = 50; remaining >= 0; remaining--)
        {
            await System.Threading.Tasks.Task.Delay(100);
            _ = ApplyProps(component);
            if (string.Equals(component.Address, address, StringComparison.Ordinal)
                && string.Equals(component.PageTitle, pageTitle, StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    private static async System.Threading.Tasks.Task<bool> WaitForFailedNavigationAsync(
        VentureChrome component,
        string address,
        string retainedPageTitle)
    {
        for (var remaining = 50; remaining >= 0; remaining--)
        {
            await System.Threading.Tasks.Task.Delay(100);
            _ = ApplyProps(component);
            if (string.Equals(component.Address, address, StringComparison.Ordinal)
                && string.Equals(
                    component.PageTitle, retainedPageTitle, StringComparison.Ordinal)
                && component.StatusText.StartsWith(
                    "Load failed: HTTP status 503", StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    private static async System.Threading.Tasks.Task<bool> WaitForControlStateAsync(
        Func<bool> matches)
    {
        for (var remaining = 50; remaining >= 0; remaining--)
        {
            await System.Threading.Tasks.Task.Delay(50);
            if (matches())
            {
                return true;
            }
        }
        return false;
    }

    private static async System.Threading.Tasks.Task<T?> FindAutomationElementAsync<T>(
        DependencyObject root,
        string automationId)
        where T : FrameworkElement
    {
        for (var remaining = 50; remaining >= 0; remaining--)
        {
            if (FindAutomationElement<T>(root, automationId) is { } element)
            {
                return element;
            }
            await System.Threading.Tasks.Task.Delay(100);
        }
        return null;
    }

    private static T? FindAutomationElement<T>(DependencyObject root, string automationId)
        where T : FrameworkElement
    {
        if (root is T candidate
            && string.Equals(
                AutomationProperties.GetAutomationId(candidate),
                automationId,
                StringComparison.Ordinal))
        {
            return candidate;
        }
        var count = VisualTreeHelper.GetChildrenCount(root);
        for (var index = 0; index < count; index++)
        {
            if (FindAutomationElement<T>(VisualTreeHelper.GetChild(root, index), automationId)
                is { } found)
            {
                return found;
            }
        }
        return null;
    }

    private static void WriteInteractionResult(string path, object result)
    {
        File.WriteAllText(path, JsonSerializer.Serialize(result) + "\n");
    }

    private static void EnsureBrowser()
    {
        if (browser != IntPtr.Zero)
        {
            return;
        }

        var startUrl = Environment.GetEnvironmentVariable("VENTURE_START_URL")
            ?? "http://info.cern.ch/";
        if (!AcceptancePhaseReporting)
        {
            browser = Native.New(startUrl, ViewportWidth, ViewportHeight);
            return;
        }

        // An acceptance run: have the bridge name each step of construction.
        // The marker starts a launch section; every render appends to the log
        // afterwards, so a reader looks for the last marker.
        ReportAcceptancePhase("launch-started");
        Native.PhaseCallback report = phase =>
        {
            // Rust calls this. An exception must not unwind into it, whatever
            // its type, and a lost diagnostic line is the only cost.
            try
            {
                ReportAcceptancePhase(Marshal.PtrToStringUTF8(phase) ?? string.Empty);
            }
            catch (Exception)
            {
            }
        };
        ReportAcceptancePhase("native-new-calling");
        browser = Native.NewReporting(startUrl, ViewportWidth, ViewportHeight, report);
        GC.KeepAlive(report);
        ReportAcceptancePhase(browser == IntPtr.Zero
            ? "native-new-returned-null"
            : "native-new-returned");
    }

    private static string ApplyResponse(VentureChrome component, JsonDocument? response)
    {
        using (response)
        {
            if (response is null)
            {
                return "Status: Venture native bridge returned no state";
            }

            var root = response.RootElement;
            if (!root.TryGetProperty("props", out var props))
            {
                return "Status: Venture native bridge returned malformed state";
            }

            SetIfChanged(component.Address, props.GetProperty("address").GetString(),
                value => component.Address = value);
            SetIfChanged(component.PageTitle, props.GetProperty("page-title").GetString(),
                value => component.PageTitle = value);
            SetIfChanged(component.StatusText, props.GetProperty("status-text").GetString(),
                value => component.StatusText = value);
            component.BackDisabled = props.GetProperty("back-disabled").GetBoolean();
            component.ForwardDisabled = props.GetProperty("forward-disabled").GetBoolean();
            component.StopDisabled = props.GetProperty("stop-disabled").GetBoolean();
            SetIfChanged(component.BookmarkLabel, props.GetProperty("bookmark-label").GetString(),
                value => component.BookmarkLabel = value);
            component.BookmarkDisabled = props.GetProperty("bookmark-disabled").GetBoolean();
            SetIfChanged(component.BookmarksLabel, props.GetProperty("bookmarks-label").GetString(),
                value => component.BookmarksLabel = value);
            component.BookmarksDisabled = props.GetProperty("bookmarks-disabled").GetBoolean();
            component.BookmarksOpen = props.GetProperty("bookmarks-open").GetBoolean();
            SetIfChanged(component.BookmarksPosition,
                props.GetProperty("bookmarks-position").GetString(),
                value => component.BookmarksPosition = value);
            SetIfChanged(component.BookmarksTitle, props.GetProperty("bookmarks-title").GetString(),
                value => component.BookmarksTitle = value);
            SetIfChanged(component.BookmarksAddress,
                props.GetProperty("bookmarks-address").GetString(),
                value => component.BookmarksAddress = value);
            component.BookmarksPreviousDisabled =
                props.GetProperty("bookmarks-previous-disabled").GetBoolean();
            component.BookmarksNextDisabled =
                props.GetProperty("bookmarks-next-disabled").GetBoolean();
            component.BookmarksNavigateDisabled =
                props.GetProperty("bookmarks-navigate-disabled").GetBoolean();
            SetIfChanged(component.HistoryLabel, props.GetProperty("history-label").GetString(),
                value => component.HistoryLabel = value);
            component.HistoryDisabled = props.GetProperty("history-disabled").GetBoolean();
            component.HistoryOpen = props.GetProperty("history-open").GetBoolean();
            SetIfChanged(component.HistoryPosition,
                props.GetProperty("history-position").GetString(),
                value => component.HistoryPosition = value);
            SetIfChanged(component.HistoryTitle,
                props.GetProperty("history-title").GetString(),
                value => component.HistoryTitle = value);
            SetIfChanged(component.HistoryAddress,
                props.GetProperty("history-address").GetString(),
                value => component.HistoryAddress = value);
            component.HistoryPreviousDisabled =
                props.GetProperty("history-previous-disabled").GetBoolean();
            component.HistoryNextDisabled =
                props.GetProperty("history-next-disabled").GetBoolean();
            component.HistoryNavigateDisabled =
                props.GetProperty("history-navigate-disabled").GetBoolean();
            component.CopyAddressDisabled = props.GetProperty("copy-address-disabled").GetBoolean();
            component.OpenPageDisabled = props.GetProperty("open-page-disabled").GetBoolean();
            component.SavePageDisabled = props.GetProperty("save-page-disabled").GetBoolean();
            component.PrintPageDisabled = props.GetProperty("print-page-disabled").GetBoolean();
            component.SharePageDisabled = props.GetProperty("share-page-disabled").GetBoolean();
            component.PageInfoDisabled = props.GetProperty("page-info-disabled").GetBoolean();
            component.PageInfoOpen = props.GetProperty("page-info-open").GetBoolean();
            SetIfChanged(component.PageInfoTitle, props.GetProperty("page-info-title").GetString(),
                value => component.PageInfoTitle = value);
            SetIfChanged(component.PageInfoAddress,
                props.GetProperty("page-info-address").GetString(),
                value => component.PageInfoAddress = value);
            SetIfChanged(component.PageInfoRequestedAddress,
                props.GetProperty("page-info-requested-address").GetString(),
                value => component.PageInfoRequestedAddress = value);
            SetIfChanged(component.PageInfoStatus, props.GetProperty("page-info-status").GetString(),
                value => component.PageInfoStatus = value);
            SetIfChanged(component.PageInfoResources,
                props.GetProperty("page-info-resources").GetString(),
                value => component.PageInfoResources = value);
            SetIfChanged(component.ZoomLabel, props.GetProperty("zoom-label").GetString(),
                value => component.ZoomLabel = value);
            component.ZoomOutDisabled = props.GetProperty("zoom-out-disabled").GetBoolean();
            component.ZoomResetDisabled = props.GetProperty("zoom-reset-disabled").GetBoolean();
            component.ZoomInDisabled = props.GetProperty("zoom-in-disabled").GetBoolean();
            component.ViewSourceDisabled = props.GetProperty("view-source-disabled").GetBoolean();
            component.ViewSourceOpen = props.GetProperty("view-source-open").GetBoolean();
            SetIfChanged(component.ViewSourceTitle, props.GetProperty("view-source-title").GetString(),
                value => component.ViewSourceTitle = value);
            SetIfChanged(component.ViewSourceAddress,
                props.GetProperty("view-source-address").GetString(),
                value => component.ViewSourceAddress = value);
            SetIfChanged(component.ViewSourceContent,
                props.GetProperty("view-source-content").GetString(),
                value => component.ViewSourceContent = value);
            component.FindOpen = props.GetProperty("find-open").GetBoolean();
            SetIfChanged(component.FindQuery, props.GetProperty("find-query").GetString(),
                value => component.FindQuery = value);
            SetIfChanged(component.FindResultLabel, props.GetProperty("find-result-label").GetString(),
                value => component.FindResultLabel = value);
            component.FindDisabled = props.GetProperty("find-disabled").GetBoolean();
            component.NavigationDisabled = props.GetProperty("navigation-disabled").GetBoolean();

            if (root.TryGetProperty("error", out var error))
            {
                return $"Status: {error.GetString()}";
            }
            return $"Status: {component.StatusText}";
        }
    }

    private static void SetIfChanged(string current, string? next, Action<string> set)
    {
        next ??= string.Empty;
        if (!string.Equals(current, next, StringComparison.Ordinal))
        {
            set(next);
        }
    }

    private sealed class VentureContentSurface : ContentControl
    {
        private readonly VentureChrome component;
        private readonly Image image;
        private readonly ScrollBar verticalScrollBar;
        private WriteableBitmap? bitmap;
        private uint pixelWidth;
        private uint pixelHeight;
        private double acceptedResizeWidth;
        private double acceptedResizeHeight;
        private uint acceptedRenderBaselineWidth;
        private uint acceptedRenderBaselineHeight;
        private bool hoverUsesHandCursor;
        private bool updatingScrollBar;

        internal VentureContentSurface(VentureChrome component)
        {
            this.component = component;
            Background = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 255, 255, 255));
            image = new Image { Stretch = Stretch.Fill };
            verticalScrollBar = new ScrollBar
            {
                Orientation = Orientation.Vertical,
                Minimum = 0,
                SmallChange = 40,
            };
            var contentGrid = new Grid();
            contentGrid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = new GridLength(1, GridUnitType.Star),
            });
            contentGrid.ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = GridLength.Auto,
            });
            Grid.SetColumn(image, 0);
            Grid.SetColumn(verticalScrollBar, 1);
            contentGrid.Children.Add(image);
            contentGrid.Children.Add(verticalScrollBar);
            HorizontalContentAlignment = HorizontalAlignment.Stretch;
            VerticalContentAlignment = VerticalAlignment.Stretch;
            Content = contentGrid;
            IsTabStop = true;
            SizeChanged += OnSizeChanged;
            KeyDown += OnKeyDown;
            CharacterReceived += OnCharacterReceived;
            PointerPressed += OnPointerPressed;
            PointerMoved += OnPointerMoved;
            PointerExited += OnPointerExited;
            PointerWheelChanged += OnPointerWheelChanged;
            PointerReleased += OnPointerReleased;
            verticalScrollBar.ValueChanged += OnScrollBarValueChanged;
        }

        internal void Refresh()
        {
            if (browser == IntPtr.Zero)
            {
                return;
            }

            var required = Native.RenderBgra(browser, null, 0, out var width, out var height);
            if (AcceptancePhaseReporting)
            {
                ReportAcceptancePhase($"render-size-read bytes={required} {width}x{height}");
            }
            if (required == 0 || width == 0 || height == 0 || required > int.MaxValue)
            {
                return;
            }

            var pixels = new byte[(int)required];
            var written = Native.RenderBgra(browser, pixels, pixels.Length, out width, out height);
            ReportAcceptancePhase("render-pixels-written");
            if (written != required)
            {
                return;
            }

            if (bitmap is null || pixelWidth != width || pixelHeight != height)
            {
                bitmap = new WriteableBitmap((int)width, (int)height);
                image.Source = bitmap;
                pixelWidth = width;
                pixelHeight = height;
            }
            ReportAcceptancePhase("bitmap-allocated");

            using (var stream = bitmap.PixelBuffer.AsStream())
            {
                stream.Seek(0, SeekOrigin.Begin);
                stream.Write(pixels, 0, pixels.Length);
            }
            ReportAcceptancePhase("bitmap-copied");
            bitmap.Invalidate();
            UpdateScrollBar();
            ReportAcceptancePhase("bitmap-invalidated");
            ReportAcceptanceIfRequested();
        }

        private void OnSizeChanged(object sender, SizeChangedEventArgs e)
        {
            if (browser == IntPtr.Zero || e.NewSize.Width <= 0 || e.NewSize.Height <= 0)
            {
                return;
            }
            if (Native.Resize(browser, e.NewSize.Width, e.NewSize.Height) != 0)
            {
                acceptedResizeWidth = e.NewSize.Width;
                acceptedResizeHeight = e.NewSize.Height;
                Refresh();
            }
        }

        private void OnPointerWheelChanged(object sender, PointerRoutedEventArgs e)
        {
            var delta = e.GetCurrentPoint(this).Properties.MouseWheelDelta;
            if (ScrollByWheelDelta(delta))
            {
                e.Handled = true;
            }
        }

        private void OnPointerPressed(object sender, PointerRoutedEventArgs e)
        {
            Focus(FocusState.Pointer);
        }

        private void OnPointerMoved(object sender, PointerRoutedEventArgs e)
        {
            _ = UpdateHoverAt(e.GetCurrentPoint(image).Position);
        }

        private void OnPointerExited(object sender, PointerRoutedEventArgs e)
        {
            _ = Native.UpdateHover(browser, double.NaN, double.NaN);
            hoverUsesHandCursor = false;
            ProtectedCursor = InputSystemCursor.Create(InputSystemCursorShape.Arrow);
            _ = ApplyProps(component);
        }

        private void OnKeyDown(object sender, KeyRoutedEventArgs e)
        {
            var shift = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift)
                & CoreVirtualKeyStates.Down) != 0;
            var control = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Control)
                & CoreVirtualKeyStates.Down) != 0;
            if (HandleKey(e.Key, e.KeyStatus.IsMenuKeyDown, control, shift, out _))
            {
                e.Handled = true;
            }
        }

        private void OnCharacterReceived(UIElement sender, CharacterReceivedRoutedEventArgs e)
        {
            if (e.Character >= 0x20 && e.Character != 0x7f
                && Native.ControlText(browser, char.ConvertFromUtf32((int)e.Character)) != 0)
            {
                Refresh();
                e.Handled = true;
            }
        }

        internal bool RunKeyboardAcceptance()
        {
            _ = Focus(FocusState.Programmatic);
            return HandleKey(VirtualKey.End, false, false, false, out var changed) && changed;
        }

        internal bool RunFocusAcceptance()
        {
            return Focus(Microsoft.UI.Xaml.FocusState.Programmatic)
                && FocusState != Microsoft.UI.Xaml.FocusState.Unfocused;
        }

        internal bool RunWheelAcceptance()
        {
            _ = Focus(FocusState.Programmatic);
            return ScrollByWheelDelta(-120);
        }

        internal bool RunScrollbarAcceptance()
        {
            UpdateScrollBar();
            if (verticalScrollBar.Visibility != Visibility.Visible
                || verticalScrollBar.Maximum <= 0
                || verticalScrollBar.ViewportSize <= 0)
            {
                return false;
            }
            verticalScrollBar.Value = verticalScrollBar.Maximum * 0.5;
            return Native.ScrollMetrics(
                    browser,
                    out var offsetY,
                    out _,
                    out _,
                    out var maxOffsetY) != 0
                && Math.Abs(offsetY - maxOffsetY * 0.5) < 0.5;
        }

        internal bool RunHistoryKeyboardAcceptance(VirtualKey key)
        {
            _ = Focus(FocusState.Programmatic);
            return HandleKey(key, true, false, false, out var changed) && changed;
        }

        private bool ScrollByWheelDelta(int delta)
        {
            if (Native.Scroll(browser, -delta) == 0)
            {
                return false;
            }
            Refresh();
            return true;
        }

        private void OnScrollBarValueChanged(object sender, RangeBaseValueChangedEventArgs e)
        {
            if (updatingScrollBar || browser == IntPtr.Zero)
            {
                return;
            }
            if (Native.ScrollTo(browser, e.NewValue) != 0)
            {
                Refresh();
            }
        }

        private void UpdateScrollBar()
        {
            if (browser == IntPtr.Zero
                || Native.ScrollMetrics(
                    browser,
                    out var offsetY,
                    out var viewportHeight,
                    out _,
                    out var maxOffsetY) == 0)
            {
                verticalScrollBar.Visibility = Visibility.Collapsed;
                return;
            }
            updatingScrollBar = true;
            try
            {
                verticalScrollBar.Visibility = maxOffsetY > 0
                    ? Visibility.Visible
                    : Visibility.Collapsed;
                verticalScrollBar.Maximum = maxOffsetY;
                verticalScrollBar.ViewportSize = viewportHeight;
                verticalScrollBar.LargeChange = viewportHeight * 0.9;
                verticalScrollBar.Value = Math.Min(offsetY, maxOffsetY);
            }
            finally
            {
                updatingScrollBar = false;
            }
        }

        internal bool RunPointerAcceptance()
        {
            _ = Focus(FocusState.Programmatic);
            return ActivateSurfacePoint(new Windows.Foundation.Point(32, 26));
        }

        internal bool RunHoverAcceptance(string linkUrl)
        {
            _ = Focus(FocusState.Programmatic);
            return HandleKey(VirtualKey.Home, false, false, false, out var changed)
                && changed
                && UpdateHoverAt(new Windows.Foundation.Point(32, 26))
                && hoverUsesHandCursor
                && string.Equals(component.StatusText, linkUrl, StringComparison.Ordinal);
        }

        internal async System.Threading.Tasks.Task<bool> RunResizeAcceptance()
        {
            var baselineWidth = ActualWidth;
            var baselineHeight = ActualHeight;
            if (baselineWidth <= 0 || baselineHeight <= 0)
            {
                return false;
            }
            if (pixelWidth == 0 || pixelHeight == 0)
            {
                return false;
            }
            acceptedResizeWidth = 0;
            acceptedResizeHeight = 0;
            acceptedRenderBaselineWidth = pixelWidth;
            acceptedRenderBaselineHeight = pixelHeight;
            Width = Math.Max(1, baselineWidth - 80);
            Height = Math.Max(1, baselineHeight - 60);
            UpdateLayout();
            for (var remaining = 20; remaining >= 0; remaining--)
            {
                if ((Math.Abs(acceptedResizeWidth - baselineWidth) > 0.5
                        || Math.Abs(acceptedResizeHeight - baselineHeight) > 0.5)
                    && pixelWidth > 0
                    && pixelHeight > 0
                    && (pixelWidth != acceptedRenderBaselineWidth
                        || pixelHeight != acceptedRenderBaselineHeight))
                {
                    return true;
                }
                await System.Threading.Tasks.Task.Delay(50);
            }
            return false;
        }

        private bool HandleKey(
            VirtualKey key,
            bool menuKeyDown,
            bool controlKeyDown,
            bool shift,
            out bool changed)
        {
            changed = false;
            if (controlKeyDown && key == VirtualKey.U)
            {
                var response = Native.Decode(Native.HandleEvent(browser, "onViewSource", null));
                ConsumeEffect(response);
                _ = ApplyResponse(component, response);
                changed = true;
                return true;
            }
            if (controlKeyDown)
            {
                var editCommand = key switch
                {
                    VirtualKey.A => "select-all",
                    VirtualKey.Z when shift => "redo",
                    VirtualKey.Z => "undo",
                    VirtualKey.Y => "redo",
                    VirtualKey.Left => "word-left",
                    VirtualKey.Right => "word-right",
                    _ => null,
                };
                if (editCommand is not null
                    && Native.ControlKey(browser, editCommand, shift ? (byte)1 : (byte)0) != 0)
                {
                    ConsumeEffect(Native.Decode(Native.TakeEffect(browser)));
                    changed = true;
                    Refresh();
                    return true;
                }
            }
            if (menuKeyDown)
            {
                var keyCode = (int)key;
                var accessCharacter = keyCode is >= 65 and <= 90 or >= 48 and <= 57
                    ? char.ConvertFromUtf32(keyCode)
                    : null;
                if (accessCharacter is not null && Native.AccessKey(browser, accessCharacter) != 0)
                {
                    ConsumeEffect(Native.Decode(Native.TakeEffect(browser)));
                    changed = true;
                    Refresh();
                    return true;
                }
                var historyEvent = key switch
                {
                    VirtualKey.Left => "onBack",
                    VirtualKey.Right => "onForward",
                    _ => null,
                };
                if (historyEvent is not null)
                {
                    _ = ApplyResponse(
                        component,
                        Native.Decode(Native.HandleEvent(browser, historyEvent, null)));
                    Refresh();
                    changed = true;
                    return true;
                }
            }

            var controlKey = key switch
            {
                VirtualKey.Tab => "tab",
                VirtualKey.Back => "backspace",
                VirtualKey.Delete => "delete",
                VirtualKey.Left => "arrow-left",
                VirtualKey.Right => "arrow-right",
                VirtualKey.Up => "arrow-up",
                VirtualKey.Down => "arrow-down",
                VirtualKey.Home => "home",
                VirtualKey.End => "end",
                VirtualKey.Enter => "enter",
                VirtualKey.Space => "space",
                _ => null,
            };
            if (!controlKeyDown && !menuKeyDown && controlKey is not null
                && Native.ControlKey(browser, controlKey, shift ? (byte)1 : (byte)0) != 0)
            {
                ConsumeEffect(Native.Decode(Native.TakeEffect(browser)));
                changed = true;
                Refresh();
                return true;
            }

            var command = key switch
            {
                VirtualKey.Up => "line-up",
                VirtualKey.Down => "line-down",
                VirtualKey.PageUp => "page-up",
                VirtualKey.PageDown => "page-down",
                VirtualKey.Space when shift => "page-up",
                VirtualKey.Space => "page-down",
                VirtualKey.Home => "document-start",
                VirtualKey.End => "document-end",
                _ => null,
            };
            if (command is not null)
            {
                changed = Native.ScrollCommand(browser, command) != 0;
                Refresh();
                return true;
            }
            return false;
        }

        private void OnPointerReleased(object sender, PointerRoutedEventArgs e)
        {
            if (ActivateSurfacePoint(e.GetCurrentPoint(image).Position))
            {
                e.Handled = true;
            }
        }

        private bool ActivateSurfacePoint(Windows.Foundation.Point point)
        {
            if (pixelWidth == 0 || pixelHeight == 0 || ActualWidth <= 0 || ActualHeight <= 0)
            {
                return false;
            }
            var x = point.X * pixelWidth / ActualWidth;
            var y = point.Y * pixelHeight / ActualHeight;
            if (Native.ActivateLink(browser, x, y) == 0)
            {
                return false;
            }
            ConsumeEffect(Native.Decode(Native.TakeEffect(browser)));
            _ = ApplyProps(component);
            var picker = Native.Decode(Native.FilePickerRequest(browser));
            if (picker is not null)
            {
                var retained = picker.RootElement.Clone();
                LastFilePickerRequest = retained;
                FilePickerRequested?.Invoke(retained);
            }
            return true;
        }

        private bool UpdateHoverAt(Windows.Foundation.Point point)
        {
            if (pixelWidth == 0 || pixelHeight == 0 || ActualWidth <= 0 || ActualHeight <= 0)
            {
                return false;
            }
            var x = point.X * pixelWidth / ActualWidth;
            var y = point.Y * pixelHeight / ActualHeight;
            var isLink = Native.UpdateHover(browser, x, y) != 0;
            hoverUsesHandCursor = isLink;
            ProtectedCursor = InputSystemCursor.Create(
                isLink ? InputSystemCursorShape.Hand : InputSystemCursorShape.Arrow);
            _ = ApplyProps(component);
            return isLink;
        }
    }

    private static void ReportAcceptanceIfRequested()
    {
        var path = Environment.GetEnvironmentVariable("VENTURE_BROWSER_ACCEPTANCE_PATH");
        if (string.IsNullOrWhiteSpace(path)
            || System.Threading.Interlocked.Exchange(ref acceptanceReported, 1) != 0)
        {
            return;
        }

        System.IO.File.WriteAllText(path, "{\"backend\":\"xaml\",\"status\":\"ready\"}\n");
    }

    // Phase lines are written only in an acceptance run. Callers that would
    // have to build a line first ask here, so an ordinary run builds nothing.
    private static bool AcceptancePhaseReporting =>
        !string.IsNullOrWhiteSpace(Environment.GetEnvironmentVariable(
            "VENTURE_BROWSER_ACCEPTANCE_DIAGNOSTIC_PATH"));

    private static void ReportAcceptancePhase(string phase)
    {
        try
        {
            var path = Environment.GetEnvironmentVariable(
                "VENTURE_BROWSER_ACCEPTANCE_DIAGNOSTIC_PATH");
            if (string.IsNullOrWhiteSpace(path))
            {
                return;
            }

            // One line per step, so a stalled launch shows the path it took.
            System.IO.File.AppendAllText(
                path,
                JsonSerializer.Serialize(new { backend = "xaml", phase }) + "\n");
        }
        catch (Exception error)
        {
            // A diagnostic must never stop the app, or unwind into the bridge.
            System.Diagnostics.Debug.WriteLine($"Venture phase log: {error.GetType().Name}");
        }
    }

    private static class Native
    {
        internal const string Library = "venture_browser_windows";

        [DllImport(Library, EntryPoint = "venture_browser_windows_new",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr New(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string startUrl,
            double width,
            double height);

        [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
        internal delegate void PhaseCallback(IntPtr phase);

        [DllImport(Library, EntryPoint = "venture_browser_windows_new_reporting",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr NewReporting(
            [MarshalAs(UnmanagedType.LPUTF8Str)] string startUrl,
            double width,
            double height,
            PhaseCallback report);

        [DllImport(Library, EntryPoint = "venture_browser_windows_apply_props",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr ApplyProps(IntPtr browser);

        [DllImport(Library, EntryPoint = "venture_browser_windows_handle_event",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr HandleEvent(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string name,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string? value);

        [DllImport(Library, EntryPoint = "venture_browser_windows_scroll",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte Scroll(IntPtr browser, double deltaY);

        [DllImport(Library, EntryPoint = "venture_browser_windows_scroll_command",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ScrollCommand(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string command);

        [DllImport(Library, EntryPoint = "venture_browser_windows_control_key",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ControlKey(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
            byte shift);

        [DllImport(Library, EntryPoint = "venture_browser_windows_access_key",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte AccessKey(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string character);

        [DllImport(Library, EntryPoint = "venture_browser_windows_control_text",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ControlText(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string text);

        [DllImport(Library, EntryPoint = "venture_browser_windows_control_copy",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr ControlCopy(IntPtr browser);

        [DllImport(Library, EntryPoint = "venture_browser_windows_control_cut",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr ControlCut(IntPtr browser);

        [DllImport(Library, EntryPoint = "venture_browser_windows_control_paste",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ControlPaste(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string text);

        [DllImport(Library, EntryPoint = "venture_browser_windows_caret_tick",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte CaretTick(IntPtr browser, ulong elapsedMilliseconds);

        [DllImport(Library, EntryPoint = "venture_browser_windows_ime_candidate_rect",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr ImeCandidateRect(IntPtr browser);

        [DllImport(Library, EntryPoint = "venture_browser_windows_file_picker_request",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr FilePickerRequest(IntPtr browser);

        [DllImport(Library, EntryPoint = "venture_browser_windows_control_file",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ControlFile(
            IntPtr browser,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string opaqueId,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string displayName,
            [MarshalAs(UnmanagedType.LPUTF8Str)] string? mediaType,
            byte[] bytes,
            nuint length,
            byte append);

        [DllImport(Library, EntryPoint = "venture_browser_windows_activate_link",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ActivateLink(IntPtr browser, double x, double y);

        [DllImport(Library, EntryPoint = "venture_browser_windows_take_effect",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern IntPtr TakeEffect(IntPtr browser);

        [DllImport(Library, EntryPoint = "venture_browser_windows_update_hover",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte UpdateHover(IntPtr browser, double x, double y);

        [DllImport(Library, EntryPoint = "venture_browser_windows_scroll_metrics",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ScrollMetrics(
            IntPtr browser,
            out double offsetY,
            out double viewportHeight,
            out double contentHeight,
            out double maxOffsetY);

        [DllImport(Library, EntryPoint = "venture_browser_windows_scroll_to",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte ScrollTo(IntPtr browser, double offsetY);

        [DllImport(Library, EntryPoint = "venture_browser_windows_resize",
            CallingConvention = CallingConvention.Cdecl)]
        internal static extern byte Resize(IntPtr browser, double width, double height);

        [DllImport(Library, EntryPoint = "venture_browser_windows_render_bgra",
            CallingConvention = CallingConvention.Cdecl)]
        private static extern UIntPtr RenderBgraRaw(
            IntPtr browser,
            IntPtr output,
            UIntPtr capacity,
            out uint width,
            out uint height);

        [DllImport(Library, EntryPoint = "venture_browser_windows_string_free",
            CallingConvention = CallingConvention.Cdecl)]
        private static extern void StringFree(IntPtr value);

        internal static ulong RenderBgra(
            IntPtr browser,
            byte[]? output,
            int capacity,
            out uint width,
            out uint height)
        {
            if (output is null || output.Length == 0)
            {
                return RenderBgraRaw(
                    browser,
                    IntPtr.Zero,
                    UIntPtr.Zero,
                    out width,
                    out height).ToUInt64();
            }

            var handle = GCHandle.Alloc(output, GCHandleType.Pinned);
            try
            {
                return RenderBgraRaw(
                    browser,
                    handle.AddrOfPinnedObject(),
                    (UIntPtr)(uint)Math.Max(0, capacity),
                    out width,
                    out height).ToUInt64();
            }
            finally
            {
                handle.Free();
            }
        }

        internal static JsonDocument? Decode(IntPtr value)
        {
            if (value == IntPtr.Zero)
            {
                return null;
            }
            try
            {
                var json = Marshal.PtrToStringUTF8(value);
                return json is null ? null : JsonDocument.Parse(json);
            }
            finally
            {
                StringFree(value);
            }
        }
    }
}
