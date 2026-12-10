pub mod memory;
pub mod postgres;
pub mod sandbox;

use crate::models::*;
use async_trait::async_trait;

#[async_trait]
pub trait Store: Send + Sync {
    // Auth & Employees
    async fn get_employee_by_email(&self, email: &str) -> Option<Employee>;
    async fn get_employee_by_id(&self, id: &str) -> Option<Employee>;
    async fn list_employees(
        &self,
        role: Option<&str>,
        department_id: Option<&str>,
        search: Option<&str>,
    ) -> Vec<Employee>;
    async fn create_employee(&self, emp: Employee) -> Result<Employee, String>;
    async fn update_employee(&self, id: &str, emp: Employee) -> Result<Employee, String>;
    async fn delete_employee(&self, id: &str) -> Result<(), String>;

    // Departments & Job Titles
    async fn list_departments(&self) -> Vec<Department>;
    async fn list_job_titles(&self) -> Vec<JobTitle>;

    // Attendance
    async fn get_today_attendance(&self, employee_id: &str) -> Option<Attendance>;
    async fn clock_in(
        &self,
        employee_id: &str,
        req: ClockInRequest,
        ip: Option<&str>,
    ) -> Result<Attendance, String>;
    async fn clock_out(&self, employee_id: &str) -> Result<Attendance, String>;
    async fn list_attendance(
        &self,
        employee_id: Option<&str>,
        start_date: Option<&str>,
        end_date: Option<&str>,
    ) -> Vec<Attendance>;

    // Leave
    async fn list_leave_types(&self) -> Vec<LeaveType>;
    async fn get_leave_balances(&self, employee_id: &str, year: i32) -> Vec<LeaveBalance>;
    async fn list_leave_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<LeaveRequest>;
    #[allow(dead_code)]
    async fn get_leave_request_by_id(&self, id: &str) -> Option<LeaveRequest>;
    async fn create_leave_request(&self, req: LeaveRequest) -> Result<LeaveRequest, String>;
    async fn update_leave_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<LeaveRequest, String>;

    // Payroll
    async fn list_payroll_periods(&self) -> Vec<PayrollPeriod>;
    async fn create_payroll_period(&self, period: PayrollPeriod) -> Result<PayrollPeriod, String>;
    async fn list_payslips(
        &self,
        period_id: Option<&str>,
        employee_id: Option<&str>,
    ) -> Vec<Payslip>;
    async fn generate_payslips_for_period(
        &self,
        period_id: &str,
        processed_by: &str,
    ) -> Result<(), String>;
    async fn get_salary_structure(&self, employee_id: &str) -> Option<SalaryStructure>;
    async fn save_salary_structure(&self, st: SalaryStructure) -> Result<SalaryStructure, String>;

    // Expenses
    async fn list_expenses(&self, employee_id: Option<&str>, status: Option<&str>) -> Vec<Expense>;
    #[allow(dead_code)]
    async fn get_expense_by_id(&self, id: &str) -> Option<Expense>;
    async fn create_expense(&self, exp: Expense) -> Result<Expense, String>;
    async fn update_expense_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<Expense, String>;

    // Recruitment
    async fn list_jobs(&self) -> Vec<JobPosting>;
    async fn create_job(&self, job: JobPosting) -> Result<JobPosting, String>;
    async fn list_applicants(&self, job_id: Option<&str>, stage: Option<&str>) -> Vec<Applicant>;
    async fn create_applicant(&self, app: Applicant) -> Result<Applicant, String>;
    async fn update_applicant_stage(&self, id: &str, stage: &str) -> Result<Applicant, String>;

    // Performance
    async fn list_cycles(&self) -> Vec<PerformanceCycle>;
    async fn list_goals(
        &self,
        employee_id: Option<&str>,
        cycle_id: Option<&str>,
    ) -> Vec<PerformanceGoal>;
    async fn create_goal(&self, goal: PerformanceGoal) -> Result<PerformanceGoal, String>;
    async fn update_goal(&self, id: &str, goal: PerformanceGoal)
        -> Result<PerformanceGoal, String>;

    // Audit Logs
    async fn log_action(&self, log: AuditLog);
    async fn list_audit_logs(&self, limit: usize) -> Vec<AuditLog>;

    // Dashboard Telemetry
    async fn get_dashboard_telemetry(&self) -> DashboardTelemetry;

    // Sandbox Session Management
    async fn reset_sandbox(&self, sandbox_id: &str) -> Result<(), String>;

    // WFH Requests
    async fn list_wfh_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<WfhRequest>;
    async fn create_wfh_request(&self, req: WfhRequest) -> Result<WfhRequest, String>;
    async fn update_wfh_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<WfhRequest, String>;

    // Overtime Requests
    async fn list_overtime_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<OvertimeRequest>;
    async fn create_overtime_request(
        &self,
        req: OvertimeRequest,
    ) -> Result<OvertimeRequest, String>;
    async fn update_overtime_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<OvertimeRequest, String>;

    // Salary Advances (Kasbon)
    async fn list_salary_advances(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<SalaryAdvance>;
    async fn create_salary_advance(&self, req: SalaryAdvance) -> Result<SalaryAdvance, String>;
    async fn update_salary_advance_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<SalaryAdvance, String>;
}

use std::sync::Arc;

#[derive(Clone)]
pub struct RoutedStore {
    pub main_store: Arc<dyn Store>,
    pub sandbox_manager: Arc<sandbox::SandboxManager>,
}

impl RoutedStore {
    pub fn new(main_store: Arc<dyn Store>, sandbox_manager: Arc<sandbox::SandboxManager>) -> Self {
        Self {
            main_store,
            sandbox_manager,
        }
    }

    pub async fn resolve_store(&self) -> Arc<dyn Store> {
        if let Ok(Some(sbx_id)) = crate::middleware::CURRENT_SANDBOX_ID.try_with(|id| id.clone()) {
            return self.sandbox_manager.get_or_create(&sbx_id).await;
        }
        self.main_store.clone()
    }
}

#[async_trait]
impl Store for RoutedStore {
    async fn get_employee_by_email(&self, email: &str) -> Option<Employee> {
        self.resolve_store()
            .await
            .get_employee_by_email(email)
            .await
    }
    async fn get_employee_by_id(&self, id: &str) -> Option<Employee> {
        self.resolve_store().await.get_employee_by_id(id).await
    }
    async fn list_employees(
        &self,
        role: Option<&str>,
        department_id: Option<&str>,
        search: Option<&str>,
    ) -> Vec<Employee> {
        self.resolve_store()
            .await
            .list_employees(role, department_id, search)
            .await
    }
    async fn create_employee(&self, emp: Employee) -> Result<Employee, String> {
        self.resolve_store().await.create_employee(emp).await
    }
    async fn update_employee(&self, id: &str, emp: Employee) -> Result<Employee, String> {
        self.resolve_store().await.update_employee(id, emp).await
    }
    async fn delete_employee(&self, id: &str) -> Result<(), String> {
        self.resolve_store().await.delete_employee(id).await
    }

    async fn list_departments(&self) -> Vec<Department> {
        self.resolve_store().await.list_departments().await
    }
    async fn list_job_titles(&self) -> Vec<JobTitle> {
        self.resolve_store().await.list_job_titles().await
    }

    async fn get_today_attendance(&self, employee_id: &str) -> Option<Attendance> {
        self.resolve_store()
            .await
            .get_today_attendance(employee_id)
            .await
    }
    async fn clock_in(
        &self,
        employee_id: &str,
        req: ClockInRequest,
        ip: Option<&str>,
    ) -> Result<Attendance, String> {
        self.resolve_store()
            .await
            .clock_in(employee_id, req, ip)
            .await
    }
    async fn clock_out(&self, employee_id: &str) -> Result<Attendance, String> {
        self.resolve_store().await.clock_out(employee_id).await
    }
    async fn list_attendance(
        &self,
        employee_id: Option<&str>,
        start_date: Option<&str>,
        end_date: Option<&str>,
    ) -> Vec<Attendance> {
        self.resolve_store()
            .await
            .list_attendance(employee_id, start_date, end_date)
            .await
    }

    async fn list_leave_types(&self) -> Vec<LeaveType> {
        self.resolve_store().await.list_leave_types().await
    }
    async fn get_leave_balances(&self, employee_id: &str, year: i32) -> Vec<LeaveBalance> {
        self.resolve_store()
            .await
            .get_leave_balances(employee_id, year)
            .await
    }
    async fn list_leave_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<LeaveRequest> {
        self.resolve_store()
            .await
            .list_leave_requests(employee_id, status)
            .await
    }
    async fn get_leave_request_by_id(&self, id: &str) -> Option<LeaveRequest> {
        self.resolve_store().await.get_leave_request_by_id(id).await
    }
    async fn create_leave_request(&self, req: LeaveRequest) -> Result<LeaveRequest, String> {
        self.resolve_store().await.create_leave_request(req).await
    }
    async fn update_leave_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<LeaveRequest, String> {
        self.resolve_store()
            .await
            .update_leave_request_status(id, status, approver_id, reason)
            .await
    }

    async fn list_payroll_periods(&self) -> Vec<PayrollPeriod> {
        self.resolve_store().await.list_payroll_periods().await
    }
    async fn create_payroll_period(&self, period: PayrollPeriod) -> Result<PayrollPeriod, String> {
        self.resolve_store()
            .await
            .create_payroll_period(period)
            .await
    }
    async fn list_payslips(
        &self,
        period_id: Option<&str>,
        employee_id: Option<&str>,
    ) -> Vec<Payslip> {
        self.resolve_store()
            .await
            .list_payslips(period_id, employee_id)
            .await
    }
    async fn generate_payslips_for_period(
        &self,
        period_id: &str,
        processed_by: &str,
    ) -> Result<(), String> {
        self.resolve_store()
            .await
            .generate_payslips_for_period(period_id, processed_by)
            .await
    }
    async fn get_salary_structure(&self, employee_id: &str) -> Option<SalaryStructure> {
        self.resolve_store()
            .await
            .get_salary_structure(employee_id)
            .await
    }
    async fn save_salary_structure(&self, st: SalaryStructure) -> Result<SalaryStructure, String> {
        self.resolve_store().await.save_salary_structure(st).await
    }

    async fn list_expenses(&self, employee_id: Option<&str>, status: Option<&str>) -> Vec<Expense> {
        self.resolve_store()
            .await
            .list_expenses(employee_id, status)
            .await
    }
    async fn get_expense_by_id(&self, id: &str) -> Option<Expense> {
        self.resolve_store().await.get_expense_by_id(id).await
    }
    async fn create_expense(&self, exp: Expense) -> Result<Expense, String> {
        self.resolve_store().await.create_expense(exp).await
    }
    async fn update_expense_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<Expense, String> {
        self.resolve_store()
            .await
            .update_expense_status(id, status, approver_id, reason)
            .await
    }

    async fn list_jobs(&self) -> Vec<JobPosting> {
        self.resolve_store().await.list_jobs().await
    }
    async fn create_job(&self, job: JobPosting) -> Result<JobPosting, String> {
        self.resolve_store().await.create_job(job).await
    }
    async fn list_applicants(&self, job_id: Option<&str>, stage: Option<&str>) -> Vec<Applicant> {
        self.resolve_store()
            .await
            .list_applicants(job_id, stage)
            .await
    }
    async fn create_applicant(&self, app: Applicant) -> Result<Applicant, String> {
        self.resolve_store().await.create_applicant(app).await
    }
    async fn update_applicant_stage(&self, id: &str, stage: &str) -> Result<Applicant, String> {
        self.resolve_store()
            .await
            .update_applicant_stage(id, stage)
            .await
    }

    async fn list_cycles(&self) -> Vec<PerformanceCycle> {
        self.resolve_store().await.list_cycles().await
    }
    async fn list_goals(
        &self,
        employee_id: Option<&str>,
        cycle_id: Option<&str>,
    ) -> Vec<PerformanceGoal> {
        self.resolve_store()
            .await
            .list_goals(employee_id, cycle_id)
            .await
    }
    async fn create_goal(&self, goal: PerformanceGoal) -> Result<PerformanceGoal, String> {
        self.resolve_store().await.create_goal(goal).await
    }
    async fn update_goal(
        &self,
        id: &str,
        goal: PerformanceGoal,
    ) -> Result<PerformanceGoal, String> {
        self.resolve_store().await.update_goal(id, goal).await
    }

    async fn log_action(&self, log: AuditLog) {
        self.resolve_store().await.log_action(log).await
    }
    async fn list_audit_logs(&self, limit: usize) -> Vec<AuditLog> {
        self.resolve_store().await.list_audit_logs(limit).await
    }

    async fn get_dashboard_telemetry(&self) -> DashboardTelemetry {
        self.resolve_store().await.get_dashboard_telemetry().await
    }

    async fn reset_sandbox(&self, sandbox_id: &str) -> Result<(), String> {
        self.sandbox_manager.reset(sandbox_id).await;
        Ok(())
    }

    async fn list_wfh_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<WfhRequest> {
        self.resolve_store()
            .await
            .list_wfh_requests(employee_id, status)
            .await
    }
    async fn create_wfh_request(&self, req: WfhRequest) -> Result<WfhRequest, String> {
        self.resolve_store().await.create_wfh_request(req).await
    }
    async fn update_wfh_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<WfhRequest, String> {
        self.resolve_store()
            .await
            .update_wfh_request_status(id, status, approver_id, reason)
            .await
    }

    async fn list_overtime_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<OvertimeRequest> {
        self.resolve_store()
            .await
            .list_overtime_requests(employee_id, status)
            .await
    }
    async fn create_overtime_request(
        &self,
        req: OvertimeRequest,
    ) -> Result<OvertimeRequest, String> {
        self.resolve_store()
            .await
            .create_overtime_request(req)
            .await
    }
    async fn update_overtime_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<OvertimeRequest, String> {
        self.resolve_store()
            .await
            .update_overtime_request_status(id, status, approver_id, reason)
            .await
    }

    async fn list_salary_advances(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<SalaryAdvance> {
        self.resolve_store()
            .await
            .list_salary_advances(employee_id, status)
            .await
    }
    async fn create_salary_advance(&self, req: SalaryAdvance) -> Result<SalaryAdvance, String> {
        self.resolve_store().await.create_salary_advance(req).await
    }
    async fn update_salary_advance_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<SalaryAdvance, String> {
        self.resolve_store()
            .await
            .update_salary_advance_status(id, status, approver_id, reason)
            .await
    }
}
