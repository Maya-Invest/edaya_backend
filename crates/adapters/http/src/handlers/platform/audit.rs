use super::PlatformRequest;

/// Record only trusted handler names, never the request payload or exception text.
pub fn audit_action(req: &PlatformRequest) -> Option<&'static str> {
    if req.method != "POST" {
        return None;
    }
    Some(match req.path.strip_prefix("/core/platform/")? {
        "integrations/list" => "administration.listIntegrations",
        "integrations/create" => "administration.createIntegration",
        "integrations/update" => "administration.updateIntegration",
        "integrations/rotate" => "administration.rotateIntegration",
        "integrations/revoke" => "administration.revokeIntegration",
        "creation-invitations/list" => "administration.listCreationInvitations",
        "creation-invitations/issue" => "administration.issueCreationInvitation",
        "creation-invitations/act" => "administration.actCreationInvitation",
        "support/list" => "administration.listSupportCases",
        "support/create" => "administration.createSupportCase",
        "support/update" => "administration.updateSupportCase",
        "support/reply" => "administration.replySupportCase",
        "support/grants" => "administration.listSupportGrants",
        "support/request-access" => "administration.requestSupportGrant",
        "support/decide-access" => "administration.decideSupportGrant",
        "support/read" => "administration.readSupport",
        "accounts/inspect" => "administration.inspectAccount",
        "accounts/revoke-sessions" => "administration.revokeAccountSessions",
        "activity/list" => "administration.listActivity",
        "operations/list" => "administration.listOperations",
        "operations/retry" => "administration.retryOperation",
        "operators/update" => "administration.updateOperator",
        "settings/get" => "administration.getSettings",
        "settings/update" => "administration.updateSettings",
        "schools/with-organizations" => "administration.listSchoolsWithOrganizations",
        "schools/list" => "administration.listSchools",
        "schools/update" => "administration.updateSchool",
        "organizations/list" => "administration.listOrganizations",
        "organizations/save" => "administration.saveOrganization",
        "metrics/get" => "administration.getMetrics",
        "metrics/overview" => "administration.getPlatformOverview",
        "metrics/attention" => "administration.getAttention",
        "metrics/deliveries" => "administration.getDeliveryTrend",
        _ => return None,
    })
}
