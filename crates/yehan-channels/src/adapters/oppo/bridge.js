// What the account page expects from the phone app around it (`HeytapNativeApi`).
// Every call is reported; those that need no window are answered here right away.
(function () {
  if (window.HeytapNativeApi) return;
  const C = __CONFIG__;
  const ok = (data) => ({ code: 0, msg: 'success!', data: data });
  const unsupported = { code: 1, msg: 'unsupported operation!', data: {} };

  const answers = {
    'accountExternalSdk.getSDKConfig': ok({
      bizk: C.bizk,
      brand: 'other',
      business: C.host,
      country: C.country,
      envInfo: JSON.stringify({
        appId: C.appId,
        deviceId: C.deviceId,
        envParam: '',
        pkgName: C.sdk,
        pkgNameSign: C.sdkSign
      })
    }),
    'vip.getClientContext': ok({
      ColorOsVersion: '0',
      GUID: C.guid,
      appVersion: 0,
      buzRegion: '',
      deviceId: C.guid,
      deviceRegion: C.country,
      fromPackageName: C.host,
      isHTExp: false,
      language: 'zh',
      languageTag: 'zh-CN',
      locale: 'zh_CN',
      model: C.model,
      openId: C.guid,
      packagename: C.host,
      payApkVersionCode: 0,
      romBuildDisplay: C.rom,
      timeZone: 'Asia/Shanghai'
    }),
    'account.getCurrentDomain': ok({ domain: C.domain }),
    'vip.reportWebLog': ok({}),
    'accountExternalSdk.getSupportThirdLoginTypes': ok({ loginTypes: '[]' }),
    'accountExternalSdk.isOpLogin': { code: 5999, msg: 'handleJsApi failed! exception', data: {} },
    'account.getClientHeader': unsupported,
    'vip.getToken': ok({
      accountName: '',
      classifyByAge: '',
      country: '',
      ssoid: '',
      ssoid_s: '',
      token: '',
      token_s: ''
    }),
    'vip.getHeaderJson': ok(C.headers),
    'vip.setTitle': unsupported,
    'vip.setClientTitle': ok({})
  };

  window.HeytapNativeApi = {
    getNavBarType: function () { return 0; },
    invoke: function (method, param, callbackid) {
      try {
        window.chrome.webview.postMessage(
          JSON.stringify({ method: method, param: param, callbackid: callbackid })
        );
      } catch (e) {}
      // Answered from outside once the page they open is done.
      if (method === 'account.CallMethodExecutor' || method === 'vip.openAndObserveWebview') {
        return true;
      }
      setTimeout(function () {
        const answer = answers[method] || { code: -1, msg: 'unknown method', data: {} };
        const api = window.HeytapJsApi;
        if (api && typeof api.callback === 'function' && callbackid !== undefined && callbackid !== null) {
          try { api.callback(callbackid.toString(), JSON.stringify(answer)); } catch (e) {}
        }
      }, 0);
      return true;
    }
  };
})();
