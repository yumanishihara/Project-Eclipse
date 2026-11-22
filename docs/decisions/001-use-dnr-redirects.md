# ADR 001 — Use DNR redirects for website blocking

**Status:** Accepted for first prototype  
**Date:** 2026-11-22

## Context

Eclipse's first Chrome extension must prevent top-level navigation to five explicitly selected websites and show a blocking screen while blocking is enabled.

## Decision

Use Chrome Manifest V3 dynamic Declarative Net Request (DNR) rules to redirect eligible `main_frame` requests to an extension-owned, web-accessible `pages/blocked.html`. Install and remove the extension's reserved rule IDs in response to the popup toggle.

## Why

DNR supports browser-managed request interception and does not require continuously running JavaScript or a page content script to catch normal navigations. A redirect gives the user a visible explanation instead of only a network error.

## Tradeoffs

A redirect replaces the destination page; it is not an overlay. Some navigation/caching/service-worker paths may behave differently, and Chrome extension blocking is voluntary and can be disabled. Appropriate permissions and `web_accessible_resources` declarations are required. The prototype is not an anti-circumvention security boundary.

## Reference

https://developer.chrome.com/docs/extensions/reference/api/declarativeNetRequest
