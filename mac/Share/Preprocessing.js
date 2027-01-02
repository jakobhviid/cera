// Run by Safari in the page before Share, Cera Mail is handed it (NSExtensionJavaScriptPreprocessingFile): the page's
// title and address, which Safari does not give a share extension otherwise (ShareViewController.swift).
var ShareExtensionPreprocess = function() {};
ShareExtensionPreprocess.prototype = {
    run: function(arguments) {
        arguments.completionFunction({ "title": document.title, "URL": document.URL });
    }
};
var ExtensionPreprocessingJS = new ShareExtensionPreprocess;
